// Puts the buttons of game controllers in the usual order. Browsers do so for those that they know. Any other gives its
// buttons as the controller itself counts them, and says so by having no "mapping".
//
// Many of those, like the GameSir T4 Pro and some of 8BitDo's, count the way Android does: A, B, C, X, Y, Z, and then
// the bumpers, triggers and the rest. C and Z are counted even if the controller doesn't have them, so everything after B
// is off by one or two. That order is the only one this file changes. The game reads the controllers after that, see
// src/gamepad.rs.
(() => {
  // For each button in the usual order, its place in Android's: A B X Y, bumpers, triggers, select, start, sticks.
  const ORDER = [0, 1, 3, 4, 6, 7, 8, 9, 10, 11, 13, 14];
  const HOME = 12;
  const LEFT_TRIGGER = 6, RIGHT_TRIGGER = 7;
  // Ones that count like that have at least this many. Ones with fewer count in other ways.
  const LEAST_BUTTONS = 15;
  // After the two sticks may come how far the triggers are pulled, right before left, and then the directional pad.
  const WITH_TRIGGERS = 8, WITH_PAD = 6;
  // A direction of that pad counts as held beyond this.
  const PUSHED = 0.5;

  const OFF = { pressed: false, touched: false, value: 0 };
  const held = (is) => (is ? { pressed: true, touched: true, value: 1 } : OFF);

  // An axis rests at -1 if it is a trigger's, but some browsers say 0 until it is first moved, which would be half
  // pulled. So each only counts once it was seen at rest. By controller and axis.
  const rested = new Set();
  const pull = (pad, axis) => {
    const key = pad.index + " " + pad.id + " " + axis;
    if (pad.axes[axis] < -0.9) rested.add(key);
    return rested.has(key) ? (pad.axes[axis] + 1) / 2 : 0;
  };

  const sorted = (pad) => {
    const buttons = ORDER.map((place) => pad.buttons[place] ?? OFF);
    const { axes } = pad;
    if (axes.length >= WITH_TRIGGERS) {
      for (const [button, axis] of [[RIGHT_TRIGGER, 4], [LEFT_TRIGGER, 5]]) {
        const value = Math.max(buttons[button].value, pull(pad, axis));
        buttons[button] = { pressed: value > PUSHED, touched: value > 0, value };
      }
    }
    const [x, y] = axes.length >= WITH_PAD ? axes.slice(-2) : [0, 0];
    buttons.push(held(y < -PUSHED), held(y > PUSHED), held(x < -PUSHED), held(x > PUSHED), pad.buttons[HOME] ?? OFF);
    const { id, index, connected, timestamp } = pad;
    return { id, index, connected, timestamp, mapping: "standard", buttons, axes: axes.slice(0, 4) };
  };

  const read = navigator.getGamepads?.bind(navigator);
  if (!read) return;
  const isAndroids = (pad) => pad && pad.mapping === "" && pad.buttons.length >= LEAST_BUTTONS;
  navigator.getGamepads = () => Array.from(read(), (pad) => (isAndroids(pad) ? sorted(pad) : pad));
})();
