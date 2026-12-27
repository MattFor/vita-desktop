// The buttons of the console as line art: shapes, signs and keys, and a trace from each button to the picture.
// A view has its size, more art, the middle of each button, its trace, and shapes or boxes of its own.

import { h } from './kit.js';

const ring = (r, y = 0) => `M${-r} ${y}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0`;
const arm = (name, key, turn, x, y) => ({
    name,
    key: [key, 0.62 * x, 0.62 * y],
    shape: 'M-20-20V-52L-12-60H12L20-52V-20L0 0Z',
    sign: 'M0-54L5-47H-5Z',
    turn,
    box: [x - 22, y - 22, 44, 44]
});
const face = (name, key, sign) => ({
    name,
    key: [key, 0, 11],
    shape: ring(22),
    sign,
    box: [-22, -22, 44, 44]
});
const stick = (name, keys) => ({
    name,
    shape: ring(28),
    knob: ring(11),
    letters: [...keys].map((key, i) => [key, [0, -20, 0, 20][i], [-20, 0, 20, 0][i]]),
    box: [-28, -28, 56, 56]
});
const small = (name, text, key) => ({
    name,
    text: [text, 0, 0],
    key: [key, 0, 25],
    shape: 'M-28-11H24L28-7V11H-24L-28 7Z',
    box: [-28, -16, 56, 32]
});

export const PARTS = {
    l: { name: 'L', text: ['L', -10, 0], key: ['Q', 12, 0] },
    r: { name: 'R', text: ['R', 10, 0], key: ['E', -12, 0], flip: true },
    up: arm('Up', 'W', 0, 0, -52),
    right: arm('Right', 'D', 90, 52, 0),
    down: arm('Down', 'S', 180, 0, 52),
    left: arm('Left', 'A', 270, -52, 0),
    triangle: face('Triangle', 'V', 'M0-15L7-3H-7Z'),
    circle: face('Circle', 'C', ring(6.5, -8)),
    cross: face('Cross', 'X', 'M-5.5-14L5.5-3M5.5-14L-5.5-3'),
    square: face('Square', 'Z', 'M-5.5-14H5.5V-3H-5.5Z'),
    stickl: stick('Left stick', 'TFGH'),
    stickr: stick('Right stick', 'IJKL'),
    select: small('Select', 'Select', 'Backspace'),
    start: small('Start', 'Start', 'Enter'),
    ps: { name: 'PS', text: ['PS', 0, 0], key: ['P', 0, 28], shape: ring(15), box: [-20, -20, 40, 40] }
};

const text = (kind, [words, x, y]) => `<text class="${kind}" x="${x}" y="${y}">${words}</text>`;

// The four arms are one piece.
const CROSS = 'M-20-20V-52L-12-60H12L20-52V-20H52L60-12V12L52 20H20V52L12 60H-12L-20 52V20H-52L-60 12V-12L-52-20Z';

function draw({ size: [wide, high], art = '', at, lines = {}, shapes = {} }) {
    const parts = Object.entries(at).map(([id, [x, y]]) => {
        const { shape = shapes.shoulder, sign, knob, letters = [], turn = 0, flip, ...part } = PARTS[id];
        const turned = flip ? 'scale(-1 1)' : `rotate(${turn})`;
        const line = lines[id];
        return `<g data-of="${id}">
            ${line ? `<path class="line" d="${line}"/><path class="lit" pathLength="1" d="${line}"/>` : ''}
            <g transform="translate(${x} ${y})">
                <path class="shape" transform="${turned}" d="${shape}"/>
                ${sign ? `<path class="sign" transform="${turned}" d="${sign}"/>` : ''}
                ${letters.map((letter) => text('key-name', letter)).join('')}
                ${knob ? `<path class="knob" d="${knob}"/>` : ''}
                ${part.text ? text('name', part.text) : ''}
                ${part.key ? text('key-name', part.key) : ''}
            </g>
        </g>`;
    });
    const cross = `<path class="cross" transform="translate(${at.up})" d="${CROSS}"/>`;
    return `<svg viewBox="0 0 ${wide} ${high}" aria-hidden="true">${art}${parts.join('')}${cross}</svg>`;
}

/**
 * The buttons of all views, which are one set for the pointer. `press(id, down, event)` hears a press and its end. A
 * finger that slides to the next button presses that one.
 */
export function pad(views, press) {
    const board = h('div', { class: 'console' });
    board.innerHTML = views.map(draw).join('');
    const down = new Map();
    const lift = ({ pointerId }) => {
        if (down.has(pointerId)) press(down.get(pointerId), false);
        down.delete(pointerId);
    };
    const over = ({ clientX, clientY }) => {
        const node = document.elementFromPoint(clientX, clientY)?.closest('[data-button]');
        return board.contains(node) ? node.dataset.button : null;
    };
    for (const id of Object.keys(views[0].at)) {
        const place = ({ size: [wide, high], at, boxes = {} }, i) => {
            if (!at[id]) return `--d${i}:none`;
            const [x, y, w, tall] = boxes[id] ?? PARTS[id].box;
            const mirrored = PARTS[id].flip ? -x - w : x;
            const parts = [(at[id][0] + mirrored) / wide, (at[id][1] + y) / high, w / wide, tall / high];
            return parts.map((part, n) => `--${'xywh'[n]}${i}:${(part * 100).toFixed(2)}%`).join(';');
        };
        const key = PARTS[id].letters?.map(([letter]) => letter).join(' ') ?? PARTS[id].key[0];
        const button = h('button', {
            type: 'button',
            tabindex: -1,
            'data-button': id,
            'aria-label': PARTS[id].name,
            title: `${PARTS[id].name}: ${key}`,
            style: views.map(place).join(';'),
            onpointerdown: (event) => {
                event.preventDefault();
                if (event.button) return;
                button.setPointerCapture(event.pointerId);
                down.set(event.pointerId, id);
                press(id, true, event);
            },
            onpointermove: (event) => {
                const was = down.get(event.pointerId);
                if (!was) return;
                const now = PARTS[was].knob ? was : (over(event) ?? was);
                if (now === was && !PARTS[was].knob) return;
                if (now !== was) press(was, false);
                down.set(event.pointerId, now);
                press(now, true, event);
            },
            onpointerenter: () => light(board, id, true, 'near'),
            onpointerleave: () => light(board, id, false, 'near'),
            onpointerup: lift,
            onpointercancel: lift,
            // A screen reader clicks without a pointer.
            onclick: (event) => {
                if (event.detail) return;
                press(id, true, event);
                setTimeout(() => press(id, false), 200);
            }
        });
        board.append(button);
    }
    return board;
}

export function light(board, id, on, kind = 'held') {
    for (const node of board.querySelectorAll(`[data-of=${id}]`)) node.classList.toggle(kind, on);
}
