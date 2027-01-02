// The panel with all keys and everything that can be changed while the game runs. The Controls button and the C key
// open it. What is in it comes from the game, as JSON: see src/settings.rs and src/shortcuts.rs. The desktop app
// draws the same panel by itself, see src/panel.rs. Only there can settings be saved.
{
  const button = document.getElementById("controls");
  const panel = document.getElementById("panel");
  const canvas = document.getElementById("game");
  const hasMouse = matchMedia("(hover: hover) and (pointer: fine)").matches;
  document.body.classList.toggle("touch", !hasMouse);
  if (hasMouse) button.textContent = "Controls (C key)";

  // Whether the game had captured the mouse when the panel opened. Closing it by its key gives that back.
  let tookMouse = false;
  const show = (open) => {
    panel.hidden = !open;
    button.setAttribute("aria-expanded", open);
    if (open) {
      tookMouse = document.pointerLockElement === canvas;
      if (tookMouse) document.exitPointerLock();
    }
  };
  const close = () => {
    show(false);
    canvas.focus();
  };
  button.addEventListener("click", () => (panel.hidden ? show(true) : close()));

  const change = (id, value) => window.wasmBindings?.change_setting(id, value);

  const make = (tag, className, text) => {
    const element = document.createElement(tag);
    if (className) element.className = className;
    if (text) element.textContent = text;
    return element;
  };

  const drawKeys = (topics) => {
    const part = make("section", "keys");
    part.append(make("h2", "", hasMouse ? "Keys" : "Controls"));
    const topicBoxes = make("div", "topics");
    // Those for fingers only matter where there is no mouse, and the other way round.
    for (const topic of topics.filter((topic) => topic.touch === !hasMouse)) {
      const list = make("dl");
      for (const [keys, what] of topic.keys) {
        const names = make("dt");
        names.append(...keys.split(" ").map((key) => make("kbd", "", key)));
        list.append(names, make("dd", "", what));
      }
      const box = make("div", "topic");
      box.append(make("h3", "", topic.title), list);
      topicBoxes.append(box);
    }
    part.append(topicBoxes);
    return part;
  };

  // The way to and from walking. It goes on at once, so the panel gets out of the way.
  const drawPlayers = () => {
    const player = make("button", "player", hasMouse ? "Player on / off (P)" : "Player on / off");
    player.type = "button";
    player.addEventListener("click", () => {
      window.wasmBindings?.press_lab("walk");
      close();
    });
    second.type = "button";
    second.title = "Player 2 needs a game controller. With a single one, player 1 has the keyboard.";
    second.addEventListener("click", () => {
      window.wasmBindings?.press_second_player();
      close();
    });
    const both = make("div", "players");
    both.append(player, second);
    return both;
  };

  const second = make("button", "player", "Spawn Player 2");
  // Called from Rust when the page is split for a second player, or whole again.
  window.showSplit = (isSplit) => {
    document.body.classList.toggle("split", isSplit);
    second.textContent = isSplit ? "Remove Player 2" : "Spawn Player 2";
  };

  // What there is to change about the weapon in hand, right below the grid of them.
  const inHand = make("div", "in-hand");
  // The button of each weapon, by its name.
  const weaponButtons = new Map();
  const drawWeapons = (names) => {
    const part = make("section", "weapons");
    const grid = make("div", "weapon-grid");
    for (const name of names) {
      const button = make("button", "", name);
      button.type = "button";
      button.addEventListener("click", () => {
        window.wasmBindings?.choose_weapon(name);
        canvas.focus();
      });
      weaponButtons.set(name, button);
      grid.append(button);
    }
    part.append(make("h2", "", "Weapons"), grid, inHand);
    return part;
  };

  // Sliders for numbers that can be very different go in ever bigger steps. From 0 to 1, and back.
  const SLIDER_STEPS = 1000;
  const toShare = (s, value) => {
    if (!s.wide) return (value - s.least) / (s.most - s.least);
    const from = Math.max(s.least, s.step);
    return Math.max(0, Math.log(Math.max(value, from) / from) / Math.log(s.most / from));
  };
  const toValue = (s, share) => {
    if (share <= 0) return s.least;
    const from = Math.max(s.least, s.step);
    const value = s.wide ? from * (s.most / from) ** share : s.least + share * (s.most - s.least);
    // Big numbers don't need the smallest steps.
    const step = s.wide ? Math.max(s.step, 10 ** (Math.floor(Math.log10(value)) - 1)) : s.step;
    return Math.min(s.most, Math.round(value / step) * step);
  };

  // For each setting, by its name, what puts a new value into its line.
  const lines = new Map();

  // The button that brings back the usual value, and what shows or hides it.
  const makeBack = (s) => {
    const back = make("button", "back", "↺");
    back.type = "button";
    let usual = s.usual;
    back.addEventListener("click", () => {
      change(s.id, usual);
      canvas.focus();
    });
    const showBack = (now) => {
      usual = now.usual;
      back.title = `Back to ${now.choices[usual] ?? usual + " " + now.unit}`;
      back.setAttribute("aria-label", back.title);
      back.hidden = !now.changed;
    };
    return [back, showBack];
  };

  // One button for each choice, instead of a slider.
  const drawChoice = (s) => {
    const line = make("div", "setting choice");
    const choices = make("div", "choices");
    const buttons = s.choices.map((name, n) => {
      const button = make("button", "", name);
      button.type = "button";
      button.addEventListener("click", () => {
        change(s.id, n);
        canvas.focus();
      });
      return button;
    });
    choices.append(...buttons);
    const [back, showBack] = makeBack(s);
    lines.set(s.id, (now) => {
      showBack(now);
      buttons.forEach((button, n) => button.setAttribute("aria-pressed", n === now.value));
    });
    line.append(make("span", "", s.label), choices, back);
    return line;
  };

  const drawSlider = (s) => {
    const line = make("div", "setting");
    const slider = make("input");
    Object.assign(slider, { type: "range", min: 0, max: SLIDER_STEPS, step: 1 });
    const number = make("input");
    Object.assign(number, { type: "number", min: s.least, max: s.most, step: "any", inputMode: "decimal" });
    number.setAttribute("aria-label", s.label);
    slider.setAttribute("aria-label", s.label + ", slider");
    const [back, showBack] = makeBack(s);

    slider.addEventListener("input", () => change(s.id, toValue(s, slider.value / SLIDER_STEPS)));
    // The keys belong to the game again once the slider rests or the number is typed.
    slider.addEventListener("change", () => canvas.focus());
    number.addEventListener("change", () => {
      if (number.value !== "") change(s.id, Number(number.value));
    });
    number.addEventListener("keydown", (e) => {
      if (e.key === "Enter") canvas.focus();
    });
    lines.set(s.id, (now) => {
      showBack(now);
      if (document.activeElement !== slider) slider.value = toShare(now, now.value) * SLIDER_STEPS;
      if (document.activeElement !== number) number.value = now.value;
    });
    line.append(make("span", "", s.label), slider, number, make("span", "unit", s.unit), back);
    return line;
  };

  const drawSetting = (s) => {
    const box = make("div");
    const tells = make("p", "note");
    box.append(s.choices.length ? drawChoice(s) : drawSlider(s), tells);
    if (s.note) box.append(make("p", "note", s.note));
    const showValue = lines.get(s.id);
    lines.set(s.id, (now) => {
      box.hidden = now.hidden;
      // What follows from the number, such as how fast something flies.
      tells.hidden = !now.tells;
      tells.textContent = now.tells;
      showValue(now);
    });
    return box;
  };

  const drawSettings = (groups) => {
    const part = make("section", "settings");
    const header = make("header");
    const reset = make("button", "", "Reset all");
    reset.type = "button";
    reset.addEventListener("click", () => {
      change("reset", 0);
      canvas.focus();
    });
    header.append(make("h2", "", "Settings"), reset);
    part.append(header);
    const all = make("div", "groups");
    part.append(all);
    for (const group of groups) {
      const box = make("div", "group");
      const title = make("h3", "", group.title);
      // Those of a weapon only show while it is in hand.
      lines.set("title " + group.title, (now) => (box.hidden = now.ofWeapon && !now.inHand));
      (group.ofWeapon ? inHand : all).append(box);
      box.append(title, ...group.settings.map(drawSetting));
    }
    return part;
  };

  // Called from Rust whenever any of it changes. The list itself stays the same, so it is only made once.
  window.showSettings = (json) => {
    const { groups, keys, weapons, weapon } = JSON.parse(json);
    if (!lines.size) {
      panel.append(drawPlayers(), drawKeys(keys), drawWeapons(weapons), drawSettings(groups));
    }
    for (const [name, button] of weaponButtons) button.setAttribute("aria-pressed", name === weapon);
    for (const group of groups) {
      lines.get("title " + group.title)(group);
      for (const setting of group.settings) lines.get(setting.id)(setting);
    }
  };

  // The game only sees keys while its canvas has the focus, so the page looks after this one.
  addEventListener("keydown", (e) => {
    const types = e.target.matches?.("input[type=number]");
    if (button.hidden || types || e.repeat || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.code === "KeyC") {
      if (panel.hidden) return show(true);
      close();
      // Browsers allow this right after a key press.
      if (tookMouse) canvas.requestPointerLock?.()?.catch(() => {});
    } else if (e.key === "Escape" && !panel.hidden) {
      close();
    }
  });
  // A click or a tap beside the panel goes on playing.
  canvas.addEventListener("pointerdown", () => {
    if (!panel.hidden) show(false);
  });
}
