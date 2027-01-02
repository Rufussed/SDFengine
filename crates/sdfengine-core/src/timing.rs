//! Tells where the time goes. Whatever takes long opens a [`span`], and while somebody measures, its time is noted under
//! that name. Otherwise that costs next to nothing.
//!
//! Spans can be inside each other. Each only counts the time that no other one inside it takes, so that they add up
//! to the whole. Nothing may ever decide what happens by this, or it wouldn't be the same on every computer. That is also
//! why there is no clock in here: whoever measures brings one.

use std::cell::RefCell;

struct Book {
    /// Seconds since some moment.
    clock: fn() -> f64,
    /// The names of the spans that are open, the innermost last. The first one is never closed.
    open: Vec<&'static str>,
    /// Up to when all time was noted.
    noted: f64,
    /// Seconds by name, in the order in which they first came up.
    spent: Vec<(&'static str, f64)>,
}

impl Book {
    /// Notes the time since this was last called for the innermost span.
    fn note(&mut self) {
        let now = (self.clock)();
        let time = now - self.noted;
        self.noted = now;
        let Some(&name) = self.open.last() else {
            return;
        };
        match self.spent.iter_mut().find(|(other, _)| *other == name) {
            Some((_, spent)) => *spent += time,
            None => self.spent.push((name, time)),
        }
    }
}

thread_local! {
    static BOOK: RefCell<Option<Book>> = const { RefCell::new(None) };
}

/// Starts to measure on this thread, from nothing. All time outside of any span is noted under `name`.
pub fn start(clock: fn() -> f64, name: &'static str) {
    let book = Book {
        clock,
        open: vec![name],
        noted: clock(),
        spent: Vec::new(),
    };
    BOOK.with_borrow_mut(|now| *now = Some(book));
}

/// What was measured since this was last called, in seconds by name.
pub fn take() -> Vec<(&'static str, f64)> {
    BOOK.with_borrow_mut(|book| {
        book.as_mut().map_or_else(Vec::new, |book| {
            book.note();
            std::mem::take(&mut book.spent)
        })
    })
}

/// Stops measuring.
pub fn stop() {
    BOOK.with_borrow_mut(|book| *book = None);
}

/// From here on, time outside of any span is noted under this name.
pub fn turn_to(name: &'static str) {
    BOOK.with_borrow_mut(|book| {
        if let Some(book) = book {
            book.note();
            book.open[0] = name;
        }
    });
}

/// Time is noted under a name for as long as this lives.
#[must_use]
pub struct Span {
    /// Whether anybody measured when it was opened.
    counts: bool,
}

pub fn span(name: &'static str) -> Span {
    let counts = BOOK.with_borrow_mut(|book| {
        if let Some(book) = book {
            book.note();
            book.open.push(name);
        }
        book.is_some()
    });
    Span { counts }
}

impl Drop for Span {
    fn drop(&mut self) {
        if !self.counts {
            return;
        }
        BOOK.with_borrow_mut(|book| {
            if let Some(book) = book {
                book.note();
                // Somebody may have started afresh in between.
                if book.open.len() > 1 {
                    book.open.pop();
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    thread_local! {
        static NOW: Cell<f64> = const { Cell::new(0.0) };
    }

    fn wait(seconds: f64) {
        NOW.set(NOW.get() + seconds);
    }

    #[test]
    fn spans_add_up_to_the_whole() {
        drop(span("nobody measures"));
        start(|| NOW.get(), "outside");
        wait(1.0);
        {
            let _outer = span("outer");
            wait(2.0);
            {
                let _inner = span("inner");
                wait(4.0);
            }
            wait(8.0);
        }
        turn_to("later");
        wait(16.0);
        let spent = [
            ("outside", 1.0),
            ("outer", 10.0),
            ("inner", 4.0),
            ("later", 16.0),
        ];
        assert_eq!(take(), spent);
        // From nothing again, and an open span isn't in the way of stopping.
        let open = span("outer");
        wait(1.0);
        assert_eq!(take(), [("later", 0.0), ("outer", 1.0)]);
        stop();
        drop(open);
        assert!(take().is_empty());
    }
}
