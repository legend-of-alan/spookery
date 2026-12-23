//! The play terminal: plain lines or the game window.

use std::io;

use tokio::sync::mpsc;

use crate::protocol::{self, HostMessage, HostPayload};
use crate::text;
use crate::Error;

mod window;
use window::Window;

/// Where play shows each message and reads each line the player sends, and the last `seq` it
/// showed, so a reconnect asks for what came after.
pub struct Terminal {
    surface: Surface,
    last_seq: u64,
}

/// Plain lines on stdout and stderr with lines typed on stdin, or the game window.
enum Surface {
    Plain(Plain),
    Window(Box<Window>),
}

impl Terminal {
    /// Opens the game window and takes over the terminal until this `Terminal` is dropped.
    pub fn window() -> Result<Self, Error> {
        Ok(Self {
            surface: Surface::Window(Box::new(Window::open()?)),
            last_seq: 0,
        })
    }

    /// Prints plain lines, as text or with `raw` as protocol messages.
    pub fn plain(raw: bool) -> Self {
        Self {
            surface: Surface::Plain(Plain {
                renderer: text::Renderer::new(),
                is_raw: raw,
                stdin_lines: spawn_stdin_reader(),
            }),
            last_seq: 0,
        }
    }

    /// Shows the message and records its `seq`.
    pub(crate) fn show(
        &mut self,
        message: &HostMessage,
        view: Option<&protocol::ActorView>,
    ) -> Result<(), Error> {
        self.last_seq = self.last_seq.max(message.seq.unwrap_or(0));
        match &mut self.surface {
            Surface::Plain(plain) => {
                plain.print(message);
                Ok(())
            }
            Surface::Window(window) => window.show(message, view),
        }
    }

    /// The next line the player sends: typed on stdin, or chosen or typed in the window.
    /// `None` when stdin ends or the player quits the window.
    pub(crate) async fn next_line(
        &mut self,
        view: Option<&protocol::ActorView>,
        commands: &[String],
    ) -> Result<Option<String>, Error> {
        match &mut self.surface {
            Surface::Plain(plain) => Ok(plain.stdin_lines.recv().await),
            Surface::Window(window) => window.next_line(view, commands).await,
        }
    }

    /// Whether refusals show as their bare code.
    pub(crate) fn is_raw(&self) -> bool {
        matches!(&self.surface, Surface::Plain(plain) if plain.is_raw)
    }

    pub(crate) fn last_seq(&self) -> u64 {
        self.last_seq
    }
}

/// The plain surface. Game text goes to stdout and refusals go to stderr. With `is_raw`,
/// each message other than the picker or a refusal prints as its protocol JSON.
struct Plain {
    renderer: text::Renderer,
    is_raw: bool,
    stdin_lines: mpsc::UnboundedReceiver<String>,
}

impl Plain {
    /// The picker as text, a refusal on stderr, and any other message as its protocol JSON or its text.
    fn print(&mut self, message: &HostMessage) {
        let payload = &message.payload;
        let content = match payload {
            HostPayload::Hello {
                open,
                taken,
                pc_names,
                ..
            } => text::pc_picker::render(&text::pc_picker::build_rows(open, taken, pc_names)),
            HostPayload::Refused(refusal) => {
                eprintln!("{}", text::render_refusal(refusal, self.is_raw));
                return;
            }
            _ if self.is_raw => message.to_text(),
            _ => self.renderer.render(message),
        };
        if !content.is_empty() {
            println!("{content}");
        }
    }
}

/// Stdin lines, read on a plain thread so exit never waits for the next Enter.
fn spawn_stdin_reader() -> mpsc::UnboundedReceiver<String> {
    let (tx, rx) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        for line in io::stdin().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                return;
            }
        }
    });
    rx
}
