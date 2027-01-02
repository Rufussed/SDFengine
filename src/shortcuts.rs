//! The list of keys that the panel shows. It only tells about them. What they do is up to the files that read them,
//! so a new key has to be added here too.

/// Keys that belong together.
pub struct Topic {
    pub title: &'static str,
    /// The keys, and what they do. Several keys in one text are separated by spaces.
    pub keys: &'static [(&'static str, &'static str)],
    /// Whether it is about fingers, and only matters on a phone.
    pub is_touch: bool,
}

pub const TOPICS: &[Topic] = &[
    Topic {
        title: "Touch",
        keys: &[
            ("Drag", "Look around"),
            ("Tap", "Fire at that point"),
            ("Hold", "Light the laserBeam"),
            ("Arrows", "Walk or fly"),
        ],
        is_touch: true,
    },
    Topic {
        title: "Move",
        keys: &[
            ("W A S D", "Walk or fly, also with the arrow keys"),
            ("Mouse", "Look around"),
            ("Shift", "Hold to run"),
            (
                "Space",
                "Jump, again and again in the air. Comes back if dead",
            ),
            ("X", "Crouch, or stand up again"),
            (
                "Mouse wheel",
                "Press it and hold to grasp what is in reach. Then W pushes and S pulls",
            ),
            ("R F", "Fly straight up, down"),
            ("P", "Player on or off"),
        ],
        is_touch: false,
    },
    Topic {
        title: "Weapons",
        keys: &[
            ("Click", "Fire, hold it for the laserBeam"),
            ("Tab", "Next weapon"),
        ],
        is_touch: false,
    },
    Topic {
        title: "Lightsaber",
        keys: &[
            ("I K", "Swing up, down"),
            ("J L", "Swing left, right"),
            ("H", "Hold it straight ahead, or lower it"),
        ],
        is_touch: false,
    },
    Topic {
        title: "Game controller",
        keys: &[
            ("LS", "Left stick: walk or fly"),
            ("RS", "Right stick: look around"),
            ("RT", "Right trigger: fire, hold it for the laserBeam"),
            ("A", "Jump, or come back if dead"),
            (
                "RB",
                "Right bumper: hold to grasp, then the left stick pushes and pulls",
            ),
            (
                "D-pad",
                "Down to crouch, up to stand, left and right for the scene before and the next",
            ),
            ("Y", "Player on or off"),
            ("B", "Next weapon"),
            ("X", "The weapon used before, and back again"),
        ],
        is_touch: false,
    },
    Topic {
        title: "Scenes",
        keys: &[
            ("1 … 9 0", "Go to scene 1 to 10"),
            ("+ −", "Next scene, the one before"),
            ("Enter", "Start the scene again"),
        ],
        is_touch: false,
    },
    Topic {
        title: "Other",
        keys: &[
            ("C", "Open or close this panel"),
            (
                "Right-click",
                "Change the substance of an object, in the Linux app",
            ),
            ("Esc", "Let go of the mouse"),
            (
                "O",
                "Start the scene again and record what you do. Again: play it back and compare",
            ),
            ("B", "Shoot the foot of the building away, in scene 2"),
        ],
        is_touch: false,
    },
];

/// The list as JSON, for the page.
pub fn to_json() -> String {
    let topics = TOPICS.iter().map(|topic| {
        let keys = topic.keys.iter();
        let keys = keys.map(|(key, what)| format!("[{},{}]", json_text(key), json_text(what)));
        let keys: Vec<_> = keys.collect();
        let (title, touch) = (json_text(topic.title), topic.is_touch);
        let keys = keys.join(",");
        format!(r#"{{"title":{title},"touch":{touch},"keys":[{keys}]}}"#)
    });
    format!("[{}]", topics.collect::<Vec<_>>().join(","))
}

/// A text in quotation marks, as JSON wants it.
pub fn json_text(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}
