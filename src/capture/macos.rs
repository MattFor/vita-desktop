//! The camera through AVFoundation.
//!
//! The output is asked for the camera's own format (an empty settings dictionary), so nothing converts the range. macOS
//! may still label the picture as limited range ('420v'): only the label, because a camera of this kind has no way to
//! say more. Another pixel format would mean that something did convert, and is refused.
#![allow(unsafe_code)]

use std::{
	sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, channel, sync_channel},
	time::{Duration, Instant},
};

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchQueueAttr};
use objc2::{
	AnyThread, DefinedClass, MainThreadMarker, define_class, msg_send,
	rc::{Retained, autoreleasepool},
	runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject},
	sel,
};
use objc2_app_kit::NSApplication;
use objc2_av_foundation::{
	AVAuthorizationStatus, AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceFormat, AVCaptureDeviceInput,
	AVCaptureOutput, AVCaptureSession, AVCaptureVideoDataOutput, AVCaptureVideoDataOutputSampleBufferDelegate, AVError,
	AVMediaType, AVMediaTypeAudio, AVMediaTypeVideo,
};
use objc2_core_media::{CMSampleBuffer, CMVideoFormatDescriptionGetDimensions};
use objc2_core_video::{
	CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeight,
	CVPixelBufferGetHeightOfPlane, CVPixelBufferGetPixelFormatType, CVPixelBufferGetPlaneCount, CVPixelBufferGetWidth,
	CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
	kCVPixelFormatType_420YpCbCr8BiPlanarFullRange, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
};
use objc2_foundation::{NSDictionary, NSError};

use super::{CaptureError, Plane, Source, Transfer, WAIT, is_console_model};
use crate::frame::{Frame, Layout};

/// How long the user has to answer the permission question.
const ANSWER: Duration = Duration::from_secs(60);
/// NV12 under both of its labels.
const NV12: [u32; 2] = [
	kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
	kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
];

/// Let "Quit" and Command+Q close the window, so that the app can ask first. The menu of winit ends the program at
/// once.
pub fn quit_by_window() {
	let Some(main) = MainThreadMarker::new() else {
		return;
	};
	let app = NSApplication::sharedApplication(main);
	let menu = app.mainMenu().and_then(|bar| bar.itemAtIndex(0)?.submenu());
	let (Some(menu), Some(window)) = (menu, app.windows().firstObject()) else {
		return;
	};
	for item in menu.itemArray() {
		if item.action() == Some(sel!(terminate:)) {
			// SAFETY: every NSWindow has `performClose:`, and this window lives as long as the app.
			unsafe {
				item.setTarget(Some(window.as_ref()));
				item.setAction(Some(sel!(performClose:)));
			}
		}
	}
}

type Pictures = SyncSender<Result<Frame, CaptureError>>;

define_class!(
	// SAFETY: NSObject has no rules for its subclasses, and this one has no `Drop`.
	#[unsafe(super(NSObject))]
	#[ivars = (Pictures, Transfer)]
	struct Delegate;

	// SAFETY: it adds nothing to NSObject's own.
	unsafe impl NSObjectProtocol for Delegate {}

	// SAFETY: the signature is that of the protocol.
	unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for Delegate {
		#[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
		fn came(&self, _output: &AVCaptureOutput, sample: &CMSampleBuffer, _connection: &AVCaptureConnection) {
			let (pictures, transfer) = self.ivars();
			if let Some(picture) = copy(sample, *transfer).transpose() {
				// Full: nobody took the one before. A new one comes in 17 ms.
				let _ = pictures.try_send(picture);
			}
		}
	}
);

/// The picture in `sample`, or `None` when it has none or was cut short.
fn copy(sample: &CMSampleBuffer, transfer: Transfer) -> Result<Option<Frame>, CaptureError> {
	// SAFETY: a plain call on a live object.
	let Some(image) = (unsafe { sample.image_buffer() }) else {
		return Ok(None);
	};
	let format = CVPixelBufferGetPixelFormatType(&image);
	let size = (CVPixelBufferGetWidth(&image), CVPixelBufferGetHeight(&image));
	if !NV12.contains(&format)
		|| CVPixelBufferGetPlaneCount(&image) != 2
		|| size != (transfer.width as usize, transfer.height as usize)
	{
		let format = String::from_utf8_lossy(&format.to_be_bytes()).into_owned();
		return Err(CaptureError::Other(format!(
			"macOS converts the picture ({format}, {}x{})",
			size.0, size.1
		)));
	}
	let mut frame = Frame {
		width: 0,
		height: 0,
		layout: Layout::Nv12,
		data: Vec::new(),
		at: Instant::now(),
	};
	// SAFETY: while the buffer is locked, each plane is `stride * rows` readable bytes that nobody writes.
	unsafe {
		if CVPixelBufferLockBaseAddress(&image, CVPixelBufferLockFlags::ReadOnly) != 0 {
			return Ok(None);
		}
		let planes = [0, 1].map(|plane| {
			let start = CVPixelBufferGetBaseAddressOfPlane(&image, plane)
				.cast::<u8>()
				.cast_const();
			let stride = CVPixelBufferGetBytesPerRowOfPlane(&image, plane);
			let rows = CVPixelBufferGetHeightOfPlane(&image, plane);
			let bytes = if start.is_null() {
				&[]
			} else {
				std::slice::from_raw_parts(start, stride * rows)
			};
			Plane { bytes, stride, rows }
		});
		let whole = transfer.fill(&mut frame, &planes);
		CVPixelBufferUnlockBaseAddress(&image, CVPixelBufferLockFlags::ReadOnly);
		Ok(whole.then_some(frame))
	}
}

struct Camera {
	session: Retained<AVCaptureSession>,
	output: Retained<AVCaptureVideoDataOutput>,
	/// The output does not keep it, and without it no picture comes.
	_delegate: Retained<Delegate>,
	device: Retained<AVCaptureDevice>,
	pictures: Receiver<Result<Frame, CaptureError>>,
}

// SAFETY: AVFoundation does not bind these objects to a thread, and `Camera` is used by one thread at a time.
unsafe impl Send for Camera {}

impl Drop for Camera {
	fn drop(&mut self) {
		// SAFETY: plain calls. `stopRunning` returns when the camera is closed.
		unsafe {
			self.session.stopRunning();
			self.output.setSampleBufferDelegate_queue(None, None);
		}
	}
}

/// Whether this app may use what `kind` names. Asks the user when nobody did so before.
fn allowed(kind: Option<&'static AVMediaType>) -> bool {
	let Some(kind) = kind else { return false };
	// SAFETY: `kind` is the audio or the video type, the two that this call takes.
	match unsafe { AVCaptureDevice::authorizationStatusForMediaType(kind) } {
		AVAuthorizationStatus::Authorized => true,
		AVAuthorizationStatus::NotDetermined => {
			let (sender, answer) = channel();
			let block = RcBlock::new(move |yes: Bool| {
				let _ = sender.send(yes.as_bool());
			});
			// SAFETY: as above; the system keeps its own copy of the block.
			unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(kind, &block) };
			answer.recv_timeout(ANSWER).unwrap_or(false)
		}
		_ => false,
	}
}

/// Whether this app may hear the console. Without it, macOS gives silence and no error.
pub fn microphone_allowed() -> bool {
	// SAFETY: a constant of the system.
	allowed(unsafe { AVMediaTypeAudio })
}

/// The console's camera, by the USB ids in its model name.
fn find() -> Option<Retained<AVCaptureDevice>> {
	// Its successor wants a list of device types, and the ids below say enough.
	#[allow(deprecated)]
	// SAFETY: plain calls.
	unsafe {
		let devices = AVCaptureDevice::devicesWithMediaType(AVMediaTypeVideo?);
		devices
			.iter()
			.find(|device| is_console_model(&device.modelID().to_string()))
	}
}

pub fn open(transfers: &[Transfer]) -> Result<Box<dyn Source>, CaptureError> {
	autoreleasepool(|_| {
		// SAFETY: a constant of the system.
		if !allowed(unsafe { AVMediaTypeVideo }) {
			return Err(CaptureError::Denied);
		}
		let device = find().ok_or(CaptureError::Gone)?;
		let (transfer, format) = transfers
			.iter()
			.find_map(|&transfer| Some((transfer, format(&device, transfer)?)))
			.ok_or_else(|| CaptureError::Other("the camera does not offer this picture size".into()))?;
		start(device, transfer, &format)
	})
}

/// The device's own format that is NV12 in the size of `transfer`.
fn format(device: &AVCaptureDevice, transfer: Transfer) -> Option<Retained<AVCaptureDeviceFormat>> {
	// SAFETY: plain calls on live objects.
	unsafe {
		device.formats().iter().find(|format| {
			let format = format.formatDescription();
			let size = CMVideoFormatDescriptionGetDimensions(&format);
			let wanted = (transfer.width.cast_signed(), transfer.height.cast_signed());
			NV12.contains(&format.media_sub_type()) && (size.width, size.height) == wanted
		})
	}
}

fn start(
	device: Retained<AVCaptureDevice>,
	transfer: Transfer,
	format: &AVCaptureDeviceFormat,
) -> Result<Box<dyn Source>, CaptureError> {
	let refused = || CaptureError::Other("macOS does not accept the camera".into());
	let (sender, pictures) = sync_channel(1);
	let delegate = Delegate::alloc().set_ivars((sender, transfer));
	// SAFETY: these calls throw when the session refuses a part, when the format or the duration is not the device's own,
	// or when the device is not locked. Each of these is asked or done first.
	unsafe {
		let delegate: Retained<Delegate> = msg_send![super(delegate), init];
		let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&device).map_err(|error| failure(&error))?;
		let session = AVCaptureSession::new();
		let output = AVCaptureVideoDataOutput::new();
		output.setVideoSettings(Some(&NSDictionary::new()));
		let queue = DispatchQueue::new("vita-desktop.capture", DispatchQueueAttr::SERIAL);
		output.setSampleBufferDelegate_queue(Some(ProtocolObject::from_ref(&*delegate)), Some(&queue));
		if !session.canAddInput(&input) || !session.canAddOutput(&output) {
			return Err(refused());
		}
		session.addInput(&input);
		session.addOutput(&output);
		// The session picks a format of its own when it starts, unless the device is still locked then.
		device.lockForConfiguration().map_err(|error| failure(&error))?;
		device.setActiveFormat(format);
		let rates = format.videoSupportedFrameRateRanges();
		if let Some(fastest) = rates
			.iter()
			.max_by(|a, b| a.maxFrameRate().total_cmp(&b.maxFrameRate()))
		{
			device.setActiveVideoMinFrameDuration(fastest.minFrameDuration());
		}
		session.startRunning();
		device.unlockForConfiguration();
		let running = session.isRunning();
		let camera = Camera {
			session,
			output,
			_delegate: delegate,
			device,
			pictures,
		};
		if running { Ok(Box::new(camera)) } else { Err(refused()) }
	}
}

fn failure(error: &NSError) -> CaptureError {
	match AVError(error.code()) {
		AVError::ApplicationIsNotAuthorizedToUseDevice | AVError::ApplicationIsNotAuthorized => CaptureError::Denied,
		AVError::DeviceAlreadyUsedByAnotherSession
		| AVError::DeviceInUseByAnotherApplication
		| AVError::DeviceLockedForConfigurationByAnotherProcess => CaptureError::Busy,
		AVError::DeviceWasDisconnected | AVError::DeviceNotConnected => CaptureError::Gone,
		_ => CaptureError::Other(error.localizedDescription().to_string()),
	}
}

impl Source for Camera {
	fn next(&mut self, frame: &mut Frame) -> Result<(), CaptureError> {
		match self.pictures.recv_timeout(WAIT) {
			Ok(picture) => {
				*frame = picture?;
				Ok(())
			}
			// SAFETY: plain calls. A device that went away never comes back as the same object, and a session that an error
			// ended does not start again.
			Err(RecvTimeoutError::Timeout) if unsafe { self.device.isConnected() && self.session.isRunning() } => {
				Err(CaptureError::Timeout)
			}
			Err(_) => Err(CaptureError::Gone),
		}
	}
}
