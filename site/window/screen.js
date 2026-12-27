// The section Screen: a game that the page draws, which obeys the keys of the app. As in src/app/screen.rs and
// src/input.rs.

import { appear, button, empty, fill, h, header, move } from './kit.js';
import { light, pad } from './pad.js';
import { drawGame, drawHome, HIGH, WIDE } from './pictures.js';
import * as words from './words.js';

// Each key by its place on a US keyboard. A stick has four directions.
const KEYS = {
    ArrowUp: 'up',
    ArrowLeft: 'left',
    ArrowDown: 'down',
    ArrowRight: 'right',
    KeyW: 'up',
    KeyA: 'left',
    KeyS: 'down',
    KeyD: 'right',
    KeyZ: 'square',
    KeyX: 'cross',
    KeyC: 'circle',
    KeyV: 'triangle',
    KeyQ: 'l',
    KeyE: 'r',
    Enter: 'start',
    Backspace: 'select',
    KeyP: 'ps',
    KeyT: 'stickl up',
    KeyF: 'stickl left',
    KeyG: 'stickl down',
    KeyH: 'stickl right',
    KeyI: 'stickr up',
    KeyJ: 'stickr left',
    KeyK: 'stickr down',
    KeyL: 'stickr right'
};
// What the lamp does. The left stick is like the directional buttons, the right one looks around.
const LIKE = { 'stickr left': 'l', 'stickr right': 'r' };
const HELP = [
    ['← →', 'A, D or arrows', 'walks'],
    ['↑ ↓', 'W, S or arrows', 'more light, ducks'],
    ['✕', 'X', 'jumps'],
    ['○', 'C', 'turns the light down'],
    ['□', 'Z', 'light off and on'],
    ['△', 'V', 'another hour'],
    ['L R', 'Q, E', 'looks back and ahead'],
    ['Start', 'Enter', 'pause'],
    ['Select', 'Backspace', 'this list'],
    ['PS', 'P', 'home screen']
];

// The console, and the same buttons under the picture where there is less room.
const LEFT = {
    l: [112, 9],
    up: [95, 160],
    right: [95, 160],
    down: [95, 160],
    left: [95, 160],
    stickl: [104, 284],
    ps: [64, 350]
};
const WIDEST = {
    size: [880, 430],
    art: '<path class="body" d="M76 26H804L866 88V354L804 416H76L14 354V88Z"/><path class="glass-edge" d="M174 68H706V374H174Z"/>',
    at: {
        ...LEFT,
        r: [768, 9],
        triangle: [785, 116],
        circle: [829, 160],
        cross: [785, 204],
        square: [741, 160],
        stickr: [776, 284],
        select: [738, 350],
        start: [810, 350]
    },
    shapes: { shoulder: 'M-40 9H78V-9H-48L-110 53L-102 71Z' },
    boxes: { l: [-110, -9, 188, 62], r: [-110, -9, 188, 62] },
    lines: {
        l: 'M172 18V40L190 58V68',
        r: 'M708 18V40L690 58V68',
        up: 'M95 100L105 90H174',
        right: 'M155 160H174',
        down: 'M95 220L105 230H174',
        left: 'M49 180V234L58 243H174',
        stickl: 'M132 284H174',
        ps: 'M79 350H174',
        triangle: 'M785 94L775 84H706',
        square: 'M719 160H706',
        cross: 'M785 226L779 232H706',
        circle: 'M829 182V235L819 245H706',
        stickr: 'M748 284H706',
        select: 'M710 350H706',
        start: 'M810 339L805 334H706'
    }
};
const NARROW = {
    size: [300, 404],
    art: '<path class="glass-edge" d="M4 0H296V165H4Z"/>',
    at: {
        l: [54, 197],
        r: [246, 197],
        up: [62, 278],
        right: [62, 278],
        down: [62, 278],
        left: [62, 278],
        triangle: [238, 240],
        circle: [276, 278],
        cross: [238, 316],
        square: [200, 278],
        select: [74, 384],
        start: [226, 384],
        ps: [150, 386]
    },
    shapes: { shoulder: 'M-48-11H50V11H-40L-48 3Z' },
    boxes: { l: [-48, -14, 98, 28], r: [-48, -14, 98, 28] },
    lines: {
        l: 'M54 186V165',
        r: 'M246 186V165',
        up: 'M62 218L66 214H104L114 204V165',
        right: 'M122 270V165',
        down: 'M62 338L70 346H119L129 336V165',
        left: 'M16 298V342L28 354H124L136 342V165',
        select: 'M102 384H121L143 362V165',
        ps: 'M150 371V165',
        start: 'M198 384H179L157 362V165',
        circle: 'M276 300V342L264 354H176L164 342V165',
        cross: 'M238 338L230 346H181L171 336V165',
        square: 'M178 278V165',
        triangle: 'M238 218L234 214H196L186 204V165'
    }
};
// How long a jump takes, and how high it goes.
const [JUMP, TOP] = [730, 30];

export function screen(app) {
    const at = {};
    const held = new Set();
    const on = (what) =>
        [...held].some((name) => (LIKE[name] ?? name.replace('stickl ', '').replace('stickr ', '')) === what);
    const game = { x: 60, way: 0, jump: null, walked: 0, burns: true, glow: 0, hour: 0, home: false, paused: false };
    let last = null;
    let clock;

    const paused = () => app.state.transfers.some(({ step, pauses }) => step === 'runs' && pauses);

    function paint() {
        const { jump, walked, home } = game;
        if (!at.canvas) return;
        if (home) return drawHome(at.canvas, app.state.apps);
        const part = jump == null ? 0 : jump / JUMP;
        drawGame(at.canvas, {
            ...game,
            x: Math.round(game.x),
            way: Math.round(game.way),
            up: Math.round(4 * TOP * part * (1 - part)),
            low: on('down') && jump == null,
            glow: game.glow + (on('up') ? 6 : 0),
            step: Math.floor(walked / 6) % 2
        });
    }

    /** One picture. It runs only while something moves. */
    function go(now) {
        const time = Math.min(50, now - (last ?? now));
        last = now;
        const [left, right] = [on('left'), on('right')];
        const walk = ((right - left) * time) / 16;
        const look = ((on('r') - on('l')) * time) / 8;
        if (!game.paused && !game.home) {
            // In the middle of the picture the hills go by, at its ends the lamp stands still.
            const x = game.x + walk;
            if (x > 60 && x < 150) game.x = x;
            else game.way += walk;
            game.way += look;
            game.walked += Math.abs(walk);
            if (game.jump != null) game.jump = game.jump + time < JUMP ? game.jump + time : null;
        }
        paint();
        const moves = !game.home && !game.paused && (walk || look || game.jump != null || time === 0);
        if (moves && at.canvas?.isConnected) requestAnimationFrame(go);
        else last = null;
    }

    function start() {
        if (last != null) return;
        last = performance.now();
        requestAnimationFrame(go);
    }

    function press(name, down) {
        if (down && (held.has(name) || paused() || !app.state.linked)) return;
        if (down) held.add(name);
        else held.delete(name);
        const [button, way] = name.split(' ');
        light(at.pad, button, down || (way && [...held].some((other) => other.startsWith(button))));
        if (way) lean(button);
        if (down) {
            if (name === 'cross' && !game.paused && !game.home) game.jump ??= 0;
            if (name === 'square') game.burns = !game.burns;
            if (name === 'circle') game.glow = game.glow ? 0 : -2;
            if (name === 'triangle') game.hour = (game.hour + 1) % 5;
            if (name === 'ps') game.home = !game.home;
            if (name === 'start') game.paused = !game.paused && !game.home;
            if (name === 'select') at.help.hidden = !at.help.hidden;
        }
        at.pauses.hidden = !game.paused || game.home;
        start();
    }

    /** The knob of a stick goes where the keys push it. */
    function lean(name) {
        const to = (way) => 9 * held.has(`${name} ${way}`);
        for (const knob of at.pad.querySelectorAll(`[data-of=${name}] .knob`)) {
            knob.style.transform = `translate(${to('right') - to('left')}px, ${to('down') - to('up')}px)`;
        }
    }

    /** A press by the pointer. On a stick it counts at which side of the middle it is. */
    function push(name, down, event) {
        if (down) at.canvas.focus({ preventScroll: true });
        if (!name.startsWith('stick')) return press(name, down);
        const box = at.pad.querySelector(`[data-button=${name}]`).getBoundingClientRect();
        const x = down && event.clientX - box.left - box.width / 2;
        const y = down && event.clientY - box.top - box.height / 2;
        const way = Math.abs(x) > Math.abs(y) ? (x < 0 ? 'left' : 'right') : y < 0 ? 'up' : 'down';
        const now = down && `${name} ${way}`;
        for (const other of [...held]) if (other.startsWith(name) && other !== now) press(other, false);
        if (now) press(now, true);
    }

    function release() {
        for (const name of [...held]) press(name, false);
    }

    function keys(event) {
        const known = KEYS[event.code];
        if (event.ctrlKey || event.metaKey || event.altKey) return;
        if (event.type === 'keydown') {
            if (event.key === 'Escape' && !document.fullscreenElement) return at.canvas.blur();
            if (event.key === 'F2') photo();
            else if (event.key === 'F3') record();
            else if (!known) return;
        }
        if (known) press(known, event.type === 'keydown');
        event.preventDefault();
    }

    function photo() {
        app.say('Saved /home/demo/Pictures/Vita/2026-12-27 01-53-00.png.');
        move(at.canvas, [{ opacity: 0.3 }, { opacity: 1 }], 300);
    }

    function record() {
        const { state } = app;
        if (state.recording != null) {
            stop();
            app.say('Saved /home/demo/Pictures/Vita/2026-12-27 01-53-00.mp4.');
        } else {
            state.recording = 0;
            clock = setInterval(() => {
                state.recording += 1;
                app.changed();
            }, 1000);
        }
        app.changed();
    }

    function stop() {
        clearInterval(clock);
        app.state.recording = null;
        Object.assign(game, { x: 60, way: 0, jump: null, burns: true, glow: 0, hour: 0, home: false, paused: false });
    }

    async function full() {
        try {
            await at.canvas.requestFullscreen();
            at.canvas.focus({ preventScroll: true });
        } catch {
            app.say('This browser has no full screen for the picture.');
        }
    }

    function bar() {
        const records = app.state.recording != null;
        const why = app.state.linked ? null : '';
        fill(
            at.bar,
            at.canvas,
            button('Photo', photo, { keys: 'F2', why }),
            button(records ? 'Stop recording' : 'Record', record, {
                keys: 'F3',
                kind: records ? 'danger' : null,
                key: 'record',
                why
            }),
            button('Full screen', full, { why }),
            h('span', { class: 'dim' }, '960x544')
        );
    }

    function draw(sheet) {
        const name = { role: 'application', 'aria-label': words.PICTURE, tabindex: 0 };
        at.sheet = sheet;
        at.bar = h('div', { class: 'bar' });
        at.canvas = h('canvas', {
            width: WIDE,
            height: HIGH,
            ...name,
            onkeydown: keys,
            onkeyup: keys,
            onblur: release
        });
        at.pauses = h('p', { class: 'pauses', hidden: true }, 'Paused');
        const lines = HELP.map(([sign, key, does]) => h('li', {}, h('b', {}, sign), h('span', {}, key), does));
        at.help = h('ul', { class: 'help', hidden: true }, lines);
        at.pad = pad([WIDEST, NARROW], push);
        at.pad.setAttribute('role', 'group');
        at.pad.setAttribute('aria-label', 'Buttons of the Vita');
        at.pad.append(h('div', { class: 'glass' }, at.canvas, at.pauses));
        const dark = h('input', {
            type: 'checkbox',
            checked: app.state.dark,
            onchange: ({ target }) => {
                app.state.dark = target.checked;
                app.say(`The Vita's own screen is ${target.checked ? 'off' : 'on'}.`);
            }
        });
        const panel = h('label', { title: "Turns off the light of the Vita's own screen. The game runs on." }, dark);
        panel.append('Vita panel off');
        const picture = h('div', { class: 'picture' }, at.pad, at.help);
        const away = empty('screen', 'The picture stopped. Waiting for the Vita.', 'The app continues by itself.');
        sheet.append(header('Screen', at.bar), picture, h('div', { class: 'tools' }, panel), away);
        at.pauses.hidden = !game.paused || game.home;
        paint();
        update();
        appear(at.canvas);
    }

    function update() {
        at.sheet.classList.toggle('away', !app.state.linked);
        if (!app.state.linked || paused()) release();
        bar();
    }

    /** The page goes away. */
    function leave() {
        if (at.pad) release();
        if (app.state.recording != null) record();
    }

    return { draw, update, stop, leave };
}
