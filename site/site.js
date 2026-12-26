// The page is complete without this file. It adds the film over its first picture, and buttons that copy commands.

for (const block of document.querySelectorAll('.copy')) {
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = 'Copy';
    button.addEventListener('click', async () => {
        try {
            await navigator.clipboard.writeText(block.querySelector('pre').textContent);
            button.textContent = 'Copied';
        } catch {
            getSelection().selectAllChildren(block.querySelector('pre'));
            button.textContent = 'Press Ctrl+C';
        }
        setTimeout(() => (button.textContent = 'Copy'), 2000);
    });
    block.append(button);
}

const film = document.getElementById('film');
const wide = matchMedia('(min-width: 621px)');
const dark = matchMedia('(prefers-color-scheme: dark)');
const calm = matchMedia('(prefers-reduced-motion: reduce)');

if (film) {
    const link = document.querySelector('.story a');
    const button = document.createElement('button');
    button.type = 'button';
    let video;

    const show = () => {
        video?.remove();
        video = undefined;
        link.hidden = wide.matches;
        button.hidden = !wide.matches;
        button.textContent = 'Play the film';
        if (wide.matches && !calm.matches) play();
    };
    const play = () => {
        if (!video) {
            video = document.createElement('video');
            Object.assign(video, { muted: true, loop: true, playsInline: true, disablePictureInPicture: true });
            video.setAttribute('aria-label', 'A film of Vita Desktop: the screen, the files, a copy and a package');
            for (const kind of ['webm', 'mp4']) {
                const source = document.createElement('source');
                source.src = `${film.dataset.film}-${dark.matches ? 'dark' : 'light'}.${kind}`;
                source.type = `video/${kind}`;
                video.append(source);
            }
            video.addEventListener('play', () => (button.textContent = 'Pause the film'));
            video.addEventListener('pause', () => (button.textContent = 'Play the film'));
            film.append(video);
        }
        video.play().catch(() => (button.textContent = 'Play the film'));
    };

    button.addEventListener('click', () => (video && !video.paused ? video.pause() : play()));
    link.after(button);
    for (const query of [wide, dark, calm]) query.addEventListener('change', show);
    // The film is large: it waits for everything else.
    if (document.readyState === 'complete') show();
    else addEventListener('load', show, { once: true });
}
