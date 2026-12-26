//! The camera through Media Foundation.
//!
//! The source reader may not convert (`MF_READWRITE_DISABLE_CONVERTERS`), so the bytes arrive as the console sent them,
//! with their full range. Windows labels them as limited range or not at all, which `MF_MT_VIDEO_NOMINAL_RANGE` only
//! describes.
#![allow(unsafe_code)]

use std::{
	sync::{
		OnceLock,
		mpsc::{Receiver, RecvTimeoutError, Sender, channel},
	},
	time::Instant,
};

use windows::{
	Win32::{
		Foundation::{
			E_ACCESSDENIED, ERROR_BUSY, ERROR_DEVICE_NOT_CONNECTED, ERROR_FILE_NOT_FOUND, ERROR_GEN_FAILURE,
			ERROR_NO_SUCH_DEVICE, ERROR_SHARING_VIOLATION,
		},
		Media::MediaFoundation::*,
		System::Com::{CoIncrementMTAUsage, CoTaskMemFree},
	},
	core::{Error, HRESULT, PWSTR, Ref, implement},
};

use super::{CaptureError, Plane, Source, Transfer, WAIT, is_console_path};
use crate::frame::Frame;

const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

/// A picture on its way from a thread of Media Foundation. `None` is a gap in the stream.
struct Sample(Option<IMFSample>);

// SAFETY: samples are free-threaded: the source reader itself makes them on one thread and hands them over on another.
unsafe impl Send for Sample {}

/// The source reader calls this for each picture.
#[implement(IMFSourceReaderCallback)]
struct Callback(Sender<Result<Sample, HRESULT>>);

impl IMFSourceReaderCallback_Impl for Callback_Impl {
	fn OnReadSample(
		&self,
		status: HRESULT,
		_stream: u32,
		flags: u32,
		_time: i64,
		sample: Ref<IMFSample>,
	) -> windows::core::Result<()> {
		let ended = (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32;
		let result = if status.is_err() {
			Err(status)
		} else if flags & ended != 0 {
			Err(MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED)
		} else {
			Ok(Sample(sample.cloned()))
		};
		// The camera may be closed already.
		let _ = self.0.send(result);
		Ok(())
	}

	fn OnFlush(&self, _stream: u32) -> windows::core::Result<()> {
		Ok(())
	}

	fn OnEvent(&self, _stream: u32, _event: Ref<IMFMediaEvent>) -> windows::core::Result<()> {
		Ok(())
	}
}

/// The device itself. Shut down when dropped, or the next program finds it busy.
struct Device(IMFMediaSource);

impl Drop for Device {
	fn drop(&mut self) {
		// SAFETY: a plain call; a second shutdown only returns an error.
		let _ = unsafe { self.0.Shutdown() };
	}
}

struct Camera {
	// Before `_device`: the reader must be gone when the device shuts down.
	reader: IMFSourceReader,
	_device: Device,
	samples: Receiver<Result<Sample, HRESULT>>,
	transfer: Transfer,
	stride: usize,
}

// SAFETY: both COM objects live in the multithreaded apartment, where every thread may call them.
unsafe impl Send for Camera {}

/// Start Media Foundation once. It stays until the process ends.
fn ready() -> Result<(), CaptureError> {
	static READY: OnceLock<Result<(), Error>> = OnceLock::new();
	let start = || {
		// SAFETY: plain calls without pointers. The apartment is never given back, so no object outlives it.
		unsafe {
			CoIncrementMTAUsage()?;
			MFStartup(MF_VERSION, MFSTARTUP_LITE)
		}
	};
	READY.get_or_init(start).clone().map_err(failure)
}

pub fn open(transfers: &[Transfer]) -> Result<Box<dyn Source>, CaptureError> {
	let device = find()?.ok_or(CaptureError::Gone)?;
	start(&device, transfers)
		.map_err(failure)?
		.ok_or_else(|| CaptureError::Other("the camera does not offer this picture size".into()))
}

/// The console's camera, by the USB ids in its device path.
fn find() -> Result<Option<IMFActivate>, CaptureError> {
	ready()?;
	let list = || {
		let mut found = None;
		// SAFETY: Media Foundation fills `list` with `count` pointers, each owned by us; they are taken out once, and the
		// list is freed after its last use.
		unsafe {
			let wanted = attributes(1)?;
			wanted.SetGUID(
				&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
				&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
			)?;
			let (mut list, mut count) = (std::ptr::null_mut(), 0);
			MFEnumDeviceSources(&wanted, &mut list, &mut count)?;
			for at in 0..count as usize {
				if let Some(device) = (*list.add(at)).take()
					&& is_console_path(&path(&device))
				{
					found = Some(device);
				}
			}
			CoTaskMemFree(Some(list.cast_const().cast()));
		}
		windows::core::Result::Ok(found)
	};
	list().map_err(failure)
}

fn path(device: &IMFActivate) -> String {
	let (mut text, mut length) = (PWSTR::null(), 0);
	// SAFETY: on success `text` is a terminated string that we own; it is copied, then freed.
	unsafe {
		let key = &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK;
		if device.GetAllocatedString(key, &mut text, &mut length).is_err() {
			return String::new();
		}
		let path = text.to_string().unwrap_or_default();
		CoTaskMemFree(Some(text.0.cast_const().cast()));
		path
	}
}

fn attributes(count: u32) -> windows::core::Result<IMFAttributes> {
	let mut attributes = None;
	// SAFETY: `attributes` outlives the call that fills it.
	unsafe { MFCreateAttributes(&mut attributes, count)? };
	attributes.ok_or_else(Error::empty)
}

/// `None`: the camera knows none of `transfers`.
fn start(device: &IMFActivate, transfers: &[Transfer]) -> windows::core::Result<Option<Box<dyn Source>>> {
	let (sender, samples) = channel();
	let callback: IMFSourceReaderCallback = Callback(sender).into();
	// SAFETY: plain COM calls on objects that live until the end of the block, without pointers of ours.
	unsafe {
		let options = attributes(3)?;
		options.SetUnknown(&MF_SOURCE_READER_ASYNC_CALLBACK, &callback)?;
		options.SetUINT32(&MF_READWRITE_DISABLE_CONVERTERS, 1)?;
		options.SetUINT32(&MF_LOW_LATENCY, 1)?;
		let device = Device(device.ActivateObject()?);
		let reader = MFCreateSourceReaderFromMediaSource(&device.0, &options)?;
		for &transfer in transfers {
			let Some(format) = format(&reader, transfer) else {
				continue;
			};
			reader.SetCurrentMediaType(STREAM, None, &format)?;
			// `Lock` gives rows of the format's smallest stride, which is this one when the driver names it.
			let stride = format
				.GetUINT32(&MF_MT_DEFAULT_STRIDE)
				.map_or(0, |stride| stride.cast_signed().max(0) as usize);
			let stride = stride.max(transfer.width as usize);
			// Two requests are open at each moment, so the camera always has a place for the next picture.
			for _ in 0..2 {
				reader.ReadSample(STREAM, 0, None, None, None, None)?;
			}
			return Ok(Some(Box::new(Camera {
				reader,
				_device: device,
				samples,
				transfer,
				stride,
			})));
		}
	}
	Ok(None)
}

/// The fastest of the camera's own formats that is NV12 in the size of `transfer`.
fn format(reader: &IMFSourceReader, transfer: Transfer) -> Option<IMFMediaType> {
	let size = u64::from(transfer.width) << 32 | u64::from(transfer.height);
	let rate = |format: &IMFMediaType| {
		// SAFETY: a plain call. The upper half is the numerator, the lower half the denominator.
		let rate = unsafe { format.GetUINT64(&MF_MT_FRAME_RATE) }.unwrap_or_default();
		(rate >> 32) * 1000 / (rate & 0xffff_ffff).max(1)
	};
	// SAFETY: plain calls; the first index past the end is an error.
	let formats = (0..).map_while(|at| unsafe { reader.GetNativeMediaType(STREAM, at) }.ok());
	let same = |format: &IMFMediaType| {
		// SAFETY: plain calls.
		let (kind, area) = unsafe { (format.GetGUID(&MF_MT_SUBTYPE), format.GetUINT64(&MF_MT_FRAME_SIZE)) };
		kind.is_ok_and(|kind| kind == MFVideoFormat_NV12) && area.is_ok_and(|area| area == size)
	};
	formats.filter(same).max_by_key(rate)
}

fn failure(error: Error) -> CaptureError {
	let any = |codes: &[HRESULT]| codes.contains(&error.code());
	if any(&[E_ACCESSDENIED]) {
		CaptureError::Denied
	} else if any(&[
		// What a second program gets.
		MF_E_HW_MFT_FAILED_START_STREAMING,
		MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED,
		ERROR_BUSY.to_hresult(),
		ERROR_SHARING_VIOLATION.to_hresult(),
	]) {
		CaptureError::Busy
	} else if any(&[
		MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED,
		MF_E_SHUTDOWN,
		ERROR_DEVICE_NOT_CONNECTED.to_hresult(),
		ERROR_NO_SUCH_DEVICE.to_hresult(),
		ERROR_FILE_NOT_FOUND.to_hresult(),
		ERROR_GEN_FAILURE.to_hresult(),
	]) {
		CaptureError::Gone
	} else {
		CaptureError::Other(error.to_string())
	}
}

impl Camera {
	/// Copy a sample into `frame`. False when it was cut short.
	fn copy(&self, sample: &IMFSample, frame: &mut Frame) -> windows::core::Result<bool> {
		// SAFETY: between `Lock` and `Unlock`, `bytes` points to `length` bytes that nobody writes.
		unsafe {
			let buffer = sample.ConvertToContiguousBuffer()?;
			let (mut bytes, mut length) = (std::ptr::null_mut(), 0);
			buffer.Lock(&mut bytes, None, Some(&mut length))?;
			let whole = !bytes.is_null() && {
				let bytes = std::slice::from_raw_parts(bytes, length as usize);
				self.transfer.fill(
					frame,
					&[Plane {
						bytes,
						stride: self.stride,
						rows: self.transfer.rows(),
					}],
				)
			};
			buffer.Unlock()?;
			Ok(whole)
		}
	}
}

impl Source for Camera {
	fn next(&mut self, frame: &mut Frame) -> Result<(), CaptureError> {
		let end = Instant::now() + WAIT;
		loop {
			let sample = match self.samples.recv_timeout(end.saturating_duration_since(Instant::now())) {
				Ok(sample) => sample.map_err(|code| failure(code.into()))?,
				Err(RecvTimeoutError::Timeout) => return Err(CaptureError::Timeout),
				Err(RecvTimeoutError::Disconnected) => return Err(CaptureError::Gone),
			};
			// SAFETY: in asynchronous mode the call takes no pointers and returns at once.
			unsafe { self.reader.ReadSample(STREAM, 0, None, None, None, None) }.map_err(failure)?;
			if let Some(sample) = sample.0
				&& self.copy(&sample, frame).map_err(failure)?
			{
				return Ok(());
			}
		}
	}
}
