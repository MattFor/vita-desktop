// The section Screen: a game that the page draws, which obeys the keys of the app. As in src/app/screen.rs and
// src/input.rs.

import { appear, button, empty, fill, h, header, move } from './kit.js';
import { drawGame, drawHome, HIGH, WIDE } from './pictures.js';
import * as words from './words.js';

// The key by its place on a US keyboard, the button, its sign, its key as a word, and what it does here.
const BUTTONS = [
    ['KeyQ', 'l', 'L', 'Q', 'looks back'],
    ['ArrowLeft', 'left', '←', 'Arrow left', 'goes left'],
    ['ArrowUp', 'up', '↑', 'Arrow up', 'more light'],
    ['ArrowDown', 'down', '↓', 'Arrow down', 'ducks'],
    ['ArrowRight', 'right', '→', 'Arrow right', 'goes right'],
    ['Backspace', 'select', 'Select', 'Backspace', 'this list'],
    ['KeyP', 'ps', 'PS', 'P', 'home screen'],
    ['Enter', 'start', 'Start', 'Enter', 'pause'],
    ['KeyS', 'square', '□', 'S', 'light off and on'],
    ['KeyD', 'triangle', '△', 'D', 'another hour'],
    ['KeyC', 'circle', '○', 'C', 'turns the light down'],
    ['KeyX', 'cross', '✕', 'X', 'jumps'],
    ['KeyE', 'r', 'R', 'E', 'looks ahead']
];
const NAMES = {
    left: 'Left',
    up: 'Up',
    down: 'Down',
    right: 'Right',
    square: 'Square',
    triangle: 'Triangle',
    circle: 'Circle',
    cross: 'Cross'
};
// How long a jump takes, and how high it goes.
const [JUMP, TOP] = [730, 30];

export function screen(app) {
    const at = {};
    const held = new Set();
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
            low: held.has('down') && jump == null,
            glow: game.glow + (held.has('up') ? 6 : 0),
            step: Math.floor(walked / 6) % 2
        });
    }

    /** One picture. It runs only while something moves. */
    function go(now) {
        const time = Math.min(50, now - (last ?? now));
        last = now;
        const [left, right] = [held.has('left'), held.has('right')];
        const walk = ((right - left) * time) / 16;
        const look = ((held.has('r') - held.has('l')) * time) / 8;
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
        at.pad.querySelector(`[data-button=${name}]`)?.classList.toggle('held', down);
        if (down) {
            if (name === 'cross' && !game.paused && !game.home) game.jump ??= 0;
            if (name === 'square') game.burns = !game.burns;
            if (name === 'circle') game.glow = game.glow ? 0 : -2;
            if (name === 'triangle') game.hour = (game.hour + 1) % 5;
            if (name === 'ps') game.home = !game.home;
            if (name === 'start') game.paused = !game.paused && !game.home;
            if (name === 'select') at.help.hidden = !at.help.hidden;
            at.said.textContent = NAMES[name] ?? name.toUpperCase();
        }
        at.pauses.hidden = !game.paused || game.home;
        start();
    }

    function release() {
        for (const name of [...held]) press(name, false);
    }

    function keys(event) {
        const known = BUTTONS.find(([code]) => code === event.code);
        if (event.ctrlKey || event.metaKey || event.altKey) return;
        if (event.type === 'keydown') {
            if (event.key === 'Escape' && !document.fullscreenElement) return at.canvas.blur();
            if (event.key === 'F2') photo();
            else if (event.key === 'F3') record();
            else if (!known) return;
        }
        if (known) press(known[1], event.type === 'keydown');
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
        const lines = BUTTONS.map(([, , sign, key, does]) => h('li', {}, h('b', {}, sign), h('span', {}, key), does));
        at.help = h('ul', { class: 'help', hidden: true }, lines);
        at.said = h('span', { class: 'dim' });
        // The keys do the same, so these are for the pointer only.
        at.pad = h(
            'div',
            { class: 'buttons', 'aria-hidden': 'true' },
            BUTTONS.map(([, name, sign, key]) => {
                const down = (event) => {
                    event.preventDefault();
                    at.canvas.focus({ preventScroll: true });
                    event.currentTarget.setPointerCapture(event.pointerId);
                    press(name, true);
                };
                const up = () => press(name, false);
                const set = {
                    type: 'button',
                    tabindex: -1,
                    'data-button': name,
                    title: `${NAMES[name] ?? sign}: ${key}`
                };
                return h('button', { ...set, onpointerdown: down, onpointerup: up, onpointercancel: up }, sign);
            }),
            at.said
        );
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
        const picture = h('div', { class: 'picture' }, at.canvas, at.pauses, at.help);
        const away = empty('screen', 'The picture stopped. Waiting for the Vita.', 'The app continues by itself.');
        sheet.append(header('Screen', at.bar), picture, h('div', { class: 'tools' }, at.pad, panel), away);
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

    return { draw, update, stop };
}
