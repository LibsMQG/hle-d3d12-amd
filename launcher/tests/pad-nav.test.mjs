// The controller's navigation in the launcher's page (src/ui/index.html, between PAD-PURE-BEGIN and
// PAD-PURE-END): which buttons count as pressed, when a held direction repeats, and which element a
// direction goes to. No page and no pad needed:
//   cd launcher; node --test tests/pad-nav.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const page = readFileSync(new URL('../src/ui/index.html', import.meta.url), 'utf8');
const begin = page.indexOf('// PAD-PURE-BEGIN');
const end = page.indexOf('// PAD-PURE-END');
assert.ok(begin > 0 && end > begin, 'the page has its PAD-PURE block');
const pad = new Function(page.slice(begin, end) + '\nreturn { padHeld, padStep, padPick, padFromNative, PAD_FIRST, PAD_AGAIN };')();

const btn = pressed => ({ pressed, value: pressed ? 1 : 0 });
// A standard-mapping pad (an Xbox pad through XInput, a DualSense or DualShock 4) holding `names`.
function gamepad(names = [], axes = [0, 0, 0, 0]) {
  const at = { a: 0, b: 1, lb: 4, rb: 5, start: 9, up: 12, down: 13, left: 14, right: 15 };
  const buttons = Array.from({ length: 17 }, (_, i) => btn(names.some(n => at[n] === i)));
  return { connected: true, mapping: 'standard', buttons, axes };
}

test('buttons and the d-pad are read by name', () => {
  assert.deepEqual([...pad.padHeld([gamepad(['a', 'rb', 'down'])], new Map())].sort(), ['a', 'down', 'rb']);
  assert.equal(pad.padHeld([gamepad()], new Map()).size, 0);
  assert.equal(pad.padHeld([null, gamepad(['start'])], new Map()).has('start'), true);
});

test('the left stick is a direction past its threshold, by its larger axis', () => {
  assert.deepEqual([...pad.padHeld([gamepad([], [0.9, 0.2])], new Map())], ['right']);
  assert.deepEqual([...pad.padHeld([gamepad([], [-0.3, -0.8])], new Map())], ['up']);
  assert.equal(pad.padHeld([gamepad([], [0.4, 0])], new Map()).size, 0);
  // Held, it lets go only below the lower threshold.
  assert.deepEqual([...pad.padHeld([gamepad([], [0.4, 0])], new Map([['right', {}]]))], ['right']);
  assert.equal(pad.padHeld([gamepad([], [0.2, 0])], new Map([['right', {}]])).size, 0);
});

test('a pad with no known layout: its d-pad hat on axis 9', () => {
  const hat = v => ({ connected: true, mapping: '', buttons: [btn(false), btn(false)], axes: [0, 0, 0, 0, 0, 0, 0, 0, 0, v] });
  assert.deepEqual([...pad.padHeld([hat(-1)], new Map())], ['up']);
  assert.deepEqual([...pad.padHeld([hat(-1 + 4 / 7)], new Map())], ['right']);
  assert.deepEqual([...pad.padHeld([hat(1 / 7)], new Map())], ['down']);
  assert.deepEqual([...pad.padHeld([hat(5 / 7)], new Map())], ['left']);
  assert.deepEqual([...pad.padHeld([hat(-1 + 2 / 7)], new Map())].sort(), ['right', 'up']);
  assert.equal(pad.padHeld([hat(1.2857)], new Map()).size, 0);
  // A standard pad's axis 9 is not a hat.
  assert.equal(pad.padHeld([{ ...gamepad(), axes: [0, 0, 0, 0, 0, 0, 0, 0, 0, -1] }], new Map()).size, 0);
});

test('a press counts once; a held direction repeats', () => {
  const held = new Map();
  assert.deepEqual(pad.padStep(held, new Set(['a', 'down']), 0), ['a', 'down']);
  assert.deepEqual(pad.padStep(held, new Set(['a', 'down']), pad.PAD_FIRST - 1), []);
  assert.deepEqual(pad.padStep(held, new Set(['a', 'down']), pad.PAD_FIRST), ['down']);
  assert.deepEqual(pad.padStep(held, new Set(['a', 'down']), pad.PAD_FIRST + pad.PAD_AGAIN - 1), []);
  assert.deepEqual(pad.padStep(held, new Set(['a', 'down']), pad.PAD_FIRST + pad.PAD_AGAIN), ['down']);
  // Let go and pressed again: a new press.
  assert.deepEqual(pad.padStep(held, new Set(), 2000), []);
  assert.deepEqual(pad.padStep(held, new Set(['a']), 2001), ['a']);
});

const R = (left, top, w, h) => ({ left, top, right: left + w, bottom: top + h });

test('down goes to the next row, not to a far element nearer in height', () => {
  // A row's select on the right; the next row has a More link on the left and its select on the right.
  const from = R(700, 100, 240, 36);
  const rows = [R(150, 150, 40, 16), R(700, 160, 240, 36), R(700, 220, 240, 36)];
  assert.equal(pad.padPick(from, rows, 'down'), 1);
  assert.equal(pad.padPick(from, rows, 'up'), -1);
});

test('left and right go along a row of buttons, and stop at its end', () => {
  const seg = [R(600, 100, 60, 30), R(663, 100, 60, 30), R(726, 100, 60, 30)];
  assert.equal(pad.padPick(seg[1], seg, 'right'), 2);
  assert.equal(pad.padPick(seg[1], seg, 'left'), 0);
  assert.equal(pad.padPick(seg[2], seg.slice(0, 2), 'right'), -1);
});

test('left from the page reaches the tabs, at the same height first', () => {
  const nav = [R(7, 10, 70, 48), R(7, 61, 70, 48), R(7, 112, 70, 48)];
  assert.equal(pad.padPick(R(120, 70, 300, 20), nav, 'left'), 1);
});

test('Home: down from the cards reaches Start at the bottom right', () => {
  const start = R(900, 640, 280, 66), hintLink = R(120, 655, 80, 16), card = R(800, 400, 200, 30);
  assert.equal(pad.padPick(card, [hintLink, start], 'down'), 1);
});

test('a PlayStation pad read from HID by the launcher counts as a standard pad', () => {
  // Cross (bit 0), R1 (bit 5), d-pad left (bit 14); the left stick pushed down.
  const p = pad.padFromNative({ id: 1, name: 'DualSense', buttons: 1 | 1 << 5 | 1 << 14, axes: [0, 90, 0, -40] });
  assert.equal(p.mapping, 'standard');
  assert.deepEqual(p.axes, [0, 0.9, 0, -0.4]);
  assert.deepEqual([...pad.padHeld([p], new Map())].sort(), ['a', 'down', 'left', 'rb']);
  // Options (bit 9) is Start; nothing held is nothing.
  assert.deepEqual([...pad.padHeld([pad.padFromNative({ buttons: 1 << 9, axes: [0, 0, 0, 0] })], new Map())], ['start']);
  assert.equal(pad.padHeld([pad.padFromNative({ buttons: 0, axes: [0, 0, 0, 0] })], new Map()).size, 0);
});
