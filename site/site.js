// The page is complete without this file. It adds buttons that copy commands, and lights each part of the page as the
// line reaches it.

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

const calm = matchMedia('(prefers-reduced-motion: reduce)');

// Everything above the front of the line counts as seen: the same 40 % as --front in site.css.
const watch = new IntersectionObserver(
    (entries) => {
        for (const { target, isIntersecting } of entries)
            target.closest('.node').classList.toggle('on', isIntersecting);
        // After the first look, so that nothing is lit twice at the start.
        document.documentElement.classList.toggle('traced', !calm.matches);
    },
    { rootMargin: '1000000px 0px -40% 0px' }
);
for (const mark of document.querySelectorAll('.node > .pad, .node > .contact')) watch.observe(mark);
calm.addEventListener('change', () => document.documentElement.classList.toggle('traced', !calm.matches));
