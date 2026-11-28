use std::env;
use std::io::{self, BufRead, BufReader, Write};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use interprocess::local_socket::prelude::*;
use interprocess::local_socket::{GenericNamespaced, Listener, ListenerOptions, Name, Stream};

const ATTEMPTS: usize = 40;
const RETRY_DELAY: Duration = Duration::from_millis(50);
const ACK: &str = "ok";

/// The outcome of starting the app while another copy may already be running.
pub enum Launch {
    /// This process is the first instance and owns the socket.
    Primary(Listener),
    /// The paths were handed to the running instance; this process should exit.
    Forwarded,
}

/// Becomes the single instance, or forwards `paths` to the one already running.
///
/// Many launches can race when a file manager starts one process per selected
/// file, so a failed listen is retried as a connect.
pub fn acquire(paths: &[PathBuf]) -> io::Result<Launch> {
    let socket = socket_name();
    let message = encode(paths);
    for _ in 0..ATTEMPTS {
        if let Ok(stream) = Stream::connect(name(&socket)?)
            && forward(stream, &message).is_ok()
        {
            return Ok(Launch::Forwarded);
        }
        match ListenerOptions::new().name(name(&socket)?).try_overwrite(cfg!(unix)).create_sync() {
            Ok(listener) => return Ok(Launch::Primary(listener)),
            Err(e) if e.kind() == io::ErrorKind::AddrInUse => thread::sleep(RETRY_DELAY),
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(io::ErrorKind::AddrInUse, "another metadata instance did not respond"))
}

/// Accepts launches of later instances on a background thread and hands
/// each one's paths to `on_paths`.
pub fn serve(listener: Listener, on_paths: impl Fn(Vec<PathBuf>) + Send + 'static) {
    thread::spawn(move || {
        for connection in listener.incoming().filter_map(Result::ok) {
            let mut reader = BufReader::new(connection);
            let Ok(paths) = read_message(&mut reader) else { continue };
            let _ = reader.get_mut().write_all(format!("{ACK}\n").as_bytes());
            on_paths(paths);
        }
    });
}

/// Paths as newline-separated UTF-8, terminated by an empty line.
pub fn encode(paths: &[PathBuf]) -> String {
    let mut message: String = paths.iter().filter_map(|p| p.to_str()).map(|p| format!("{p}\n")).collect();
    message.push('\n');
    message
}

/// Reads one message written by [`encode`].
pub fn read_message(reader: &mut impl BufRead) -> io::Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for line in reader.lines() {
        let line = line?;
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            return Ok(paths);
        }
        paths.push(PathBuf::from(line));
    }
    Ok(paths)
}

fn forward(stream: Stream, message: &str) -> io::Result<()> {
    let mut reader = BufReader::new(stream);
    reader.get_mut().write_all(message.as_bytes())?;
    reader.get_mut().flush()?;
    let mut answer = String::new();
    reader.read_line(&mut answer)?;
    if answer.trim() != ACK {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "the running instance did not acknowledge"));
    }
    Ok(())
}

fn name(socket: &str) -> io::Result<Name<'_>> {
    socket.to_ns_name::<GenericNamespaced>()
}

/// One socket per user, so two people on one machine get their own windows.
fn socket_name() -> String {
    let user = env::var("USERNAME").or_else(|_| env::var("USER")).unwrap_or_default();
    let user: String = user.chars().filter(char::is_ascii_alphanumeric).collect();
    if user.is_empty() { "here.metadata.app.sock".into() } else { format!("here.metadata.app.{user}.sock") }
}

/// The files named by `file://` URLs, which is how Finder hands over documents opened with
/// "Open With" or dropped on the Dock icon. Anything that is not a file URL is ignored.
pub fn paths_from_urls(urls: Vec<String>) -> Vec<PathBuf> {
    urls.iter().filter_map(|url| path_from_url(url)).collect()
}

fn path_from_url(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    // `file://localhost/Users/x` and `file:///Users/x` both name `/Users/x`.
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    let decoded = percent_decode(path)?;
    // `file:///C:/photos` has a slash before the drive letter that Windows paths do not.
    let bytes = decoded.as_bytes();
    let drive = bytes.len() >= 3 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && bytes[2] == b':';
    Some(PathBuf::from(if drive { &decoded[1..] } else { &decoded[..] }))
}

fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let pair = text.get(at + 1..at + 3)?;
            out.push(u8::from_str_radix(pair, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Makes paths absolute so the receiving process resolves them the same way.
pub fn absolute_paths(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.into_iter().map(|p| std::path::absolute(&p).unwrap_or(p)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn messages_round_trip() {
        let paths = vec![PathBuf::from("C:/photos/a b.jpg"), PathBuf::from("/Users/x/zażółć.pdf")];
        let message = encode(&paths);
        assert_eq!(read_message(&mut Cursor::new(message)).unwrap(), paths);
    }

    #[test]
    fn empty_message_only_activates() {
        assert_eq!(encode(&[]), "\n");
        assert!(read_message(&mut Cursor::new("\n")).unwrap().is_empty());
    }

    #[test]
    fn unterminated_and_crlf_messages_are_read() {
        let paths = read_message(&mut Cursor::new("a.jpg\r\nb.png")).unwrap();
        assert_eq!(paths, vec![PathBuf::from("a.jpg"), PathBuf::from("b.png")]);
    }

    #[test]
    fn invalid_utf8_fails_without_panicking() {
        assert!(read_message(&mut Cursor::new(vec![0xFF, 0xFE, b'\n'])).is_err());
    }

    #[test]
    fn file_urls_become_paths() {
        let urls = vec![
            "file:///Users/ada/My%20Photos/a%C5%BC.jpg".to_string(),
            "file://localhost/Users/ada/b.pdf".to_string(),
            "file:///C:/photos/c.png".to_string(),
            "https://example.com/d.jpg".to_string(),
            "file:///broken%2".to_string(),
        ];
        assert_eq!(
            paths_from_urls(urls),
            vec![PathBuf::from("/Users/ada/My Photos/aż.jpg"), PathBuf::from("/Users/ada/b.pdf"), PathBuf::from("C:/photos/c.png")]
        );
    }

    #[test]
    fn absolute_paths_are_kept() {
        let path = std::env::temp_dir();
        assert_eq!(absolute_paths(vec![path.clone()]), vec![path]);
        assert!(absolute_paths(vec![PathBuf::from("x.jpg")])[0].is_absolute());
    }
}
