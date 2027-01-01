//! Shows the game and that Aurora Vision records it on the user's Discord profile. Only Discord on this PC is told, through its own pipe.

use crate::game::Game;
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The number of the app at discord.com/developers, which gives the status its name and icon. Empty turns all of this off.
pub const APP: &str = "1588531568924688539";

/// The file of every game that has a picture at Discord, and where that is. Discord gets it from there, Aurora Vision doesn't.
const PICTURES: &str = include_str!("pictures.txt");
const LOGO: &str = "https://raw.githubusercontent.com/testmann677-droid/AuroraVision/main/icon/logo.png";

const HELLO: u32 = 0;
const FRAME: u32 = 1;

/// What the profile shows: the game, its file, whether a recording runs, and since when.
type Shown = Option<(String, String, bool, u64)>;

pub struct Status {
    sender: Sender<Shown>,
    /// The process of the game and whether a recording runs, to only tell what is new.
    last: Option<(u32, bool)>,
    /// The game that was in front last, because the user also looks at other windows.
    game: Option<Game>,
    since: u64,
}

impl Status {
    pub fn new() -> Self {
        let (sender, news) = channel::<Shown>();
        std::thread::spawn(move || {
            let (mut pipe, mut shown, mut told) = (None, None, true);
            loop {
                // Without Discord it is tried again later, and otherwise this only waits.
                match news.recv_timeout(Duration::from_secs(if told { 3600 } else { 30 })) {
                    Ok(new) => (shown, told) = (new, false),
                    Err(RecvTimeoutError::Timeout) if told => continue,
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                if pipe.is_none() {
                    pipe = connect();
                }
                if let Some(p) = &mut pipe {
                    told = tell(p, FRAME, &activity(&shown)).is_ok();
                    if !told {
                        pipe = None;
                    } else if let Some((_, file, ..)) = &shown {
                        // Not the title, which can be private.
                        crate::log(&format!("Discord got the status for {file}"));
                    }
                }
                // Nothing to take back from a Discord that isn't there.
                told |= shown.is_none();
            }
        });
        Status { sender, last: None, game: None, since: 0 }
    }

    /// Cheap when nothing changed.
    pub fn update(&mut self, game: Option<Game>, recording: bool) {
        let game = game.or(self.game.filter(Game::is_running));
        self.game = game;
        let new = game.map(|g| (g.process, recording));
        if new == self.last {
            return;
        }
        let name = game.and_then(|g| g.name());
        if game.is_some() && name.is_none() {
            // A game that is still starting may have no title yet. It is tried again the next time.
            return;
        }
        if new.map(|n| n.0) != self.last.map(|n| n.0) {
            self.since = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs());
        }
        self.last = new;
        let file = game.and_then(|g| g.file()).unwrap_or_default();
        let _ = self.sender.send(name.map(|n| (n, file, recording, self.since)));
    }
}

/// Discord, its test versions and a second one each have their own number.
fn connect() -> Option<std::fs::File> {
    (0..10).find_map(|n| {
        let mut pipe = std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{n}")).ok()?;
        tell(&mut pipe, HELLO, &format!(r#"{{"v":1,"client_id":"{APP}"}}"#)).ok()?;
        Some(pipe)
    })
}

/// Sends a message and waits for the answer, or the pipe would fill up with them.
fn tell(pipe: &mut (impl Read + Write), kind: u32, text: &str) -> Result<()> {
    let mut message = [kind.to_le_bytes(), (text.len() as u32).to_le_bytes()].concat();
    message.extend_from_slice(text.as_bytes());
    pipe.write_all(&message)?;
    let mut head = [0; 8];
    pipe.read_exact(&mut head)?;
    let [answer, length] = [0, 4].map(|n| u32::from_le_bytes(head[n..n + 4].try_into().unwrap()));
    if answer != FRAME || length > 1 << 20 {
        return Err(Error::from(ErrorKind::InvalidData));
    }
    pipe.read_exact(&mut vec![0; length as usize])
}

/// The number of a game and its picture at Discord.
fn picture(file: &str, title: &str) -> Option<&'static str> {
    // Every game made with Java has the same file.
    let file = if file == "javaw" && title.starts_with("Minecraft") { "minecraft" } else { file };
    PICTURES.lines().find_map(|l| l.split_once('|').filter(|(f, _)| *f == file)).map(|(_, at)| at)
}

fn activity(shown: &Shown) -> String {
    let what = shown.as_ref().map_or("null".into(), |(title, file, recording, since)| {
        let (game, doing) = (plain(title), if *recording { "Recording right now" } else { "Catching every moment" });
        // Without a picture of the game Discord shows the logo of Aurora Vision in its place.
        let pictures = picture(file, title).map_or(String::new(), |at| {
            format!(r#","assets":{{"large_image":"https://cdn.discordapp.com/app-icons/{at}.png?size=256","large_text":"{game}","small_image":"{LOGO}","small_text":"Aurora Vision"}}"#)
        });
        // With a 2 the list of members shows the game there, and not the name of this app.
        format!(r#"{{"status_display_type":2,"details":"{game}","state":"{doing}","timestamps":{{"start":{since}}}{pictures}}}"#)
    });
    format!(r#"{{"cmd":"SET_ACTIVITY","nonce":"1","args":{{"pid":{},"activity":{what}}}}}"#, std::process::id())
}

/// Discord takes 2 to 128 letters.
fn plain(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).take(100).collect();
    format!("{name:<2}").replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Keeps what was written and has an answer ready.
    struct Fake(Vec<u8>, Cursor<Vec<u8>>);

    impl Read for Fake {
        fn read(&mut self, to: &mut [u8]) -> Result<usize> {
            self.1.read(to)
        }
    }

    impl Write for Fake {
        fn write(&mut self, data: &[u8]) -> Result<usize> {
            self.0.extend_from_slice(data);
            Ok(data.len())
        }

        fn flush(&mut self) -> Result<()> {
            Ok(())
        }
    }

    #[test]
    fn tells_discord_and_reads_the_answer() {
        let answer = |kind: u8| Cursor::new(vec![kind, 0, 0, 0, 2, 0, 0, 0, b'{', b'}']);
        let mut pipe = Fake(Vec::new(), answer(1));
        tell(&mut pipe, HELLO, "abc").unwrap();
        assert_eq!(pipe.0, [0, 0, 0, 0, 3, 0, 0, 0, b'a', b'b', b'c']);
        assert_eq!(pipe.1.position(), 10, "all of the answer");
        // Discord hangs up with a 2, for example when it doesn't know the app.
        assert!(tell(&mut Fake(Vec::new(), answer(2)), HELLO, "abc").is_err());
    }

    #[test]
    fn finds_the_pictures_of_games() {
        let valorant = picture("valorant-win64-shipping", "VALORANT").unwrap();
        let text = activity(&Some(("VALORANT".into(), "valorant-win64-shipping".into(), false, 5)));
        assert!(text.contains(&format!("app-icons/{valorant}.png")) && text.ends_with(r#""small_text":"Aurora Vision"}}}}"#), "{text}");
        assert!(picture("javaw", "Minecraft 1.21").is_some() && picture("javaw", "Other").is_none() && picture("", "").is_none());
        for line in PICTURES.lines() {
            let (_, at) = line.split_once('|').unwrap();
            let (id, hash) = at.split_once('/').unwrap();
            assert!(id.parse::<u64>().is_ok() && hash.len() >= 32 && hash.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'), "{line}");
        }
    }

    #[test]
    fn waits_for_the_title_of_a_game() {
        let (sender, news) = channel();
        let mut status = Status { sender, last: None, game: None, since: 0 };
        // It has no window, so no title either.
        let game = Game::of(std::process::id());
        status.update(Some(game), false);
        assert!(status.last.is_none() && news.try_recv().is_err());
        // Still the game while another window is in front.
        status.update(None, false);
        assert!(status.game.is_some_and(|g| g.process == game.process));
    }

    #[test]
    fn names_of_games_cannot_break_the_message() {
        let text = activity(&Some(("A \"B\" \\ C\n".into(), "x".into(), true, 5)));
        assert!(text.contains(r#""details":"A \"B\" \\ C","state":"Recording right now","timestamps":{"start":5}}"#), "{text}");
        assert!(activity(&None).ends_with(r#""activity":null}}"#));
        assert_eq!(plain("X"), "X ");
    }
}
