//! One-process-per-user enforcement.
//!
//! Windows uses named OS mutexes. Linux uses a Unix socket under
//! `$XDG_RUNTIME_DIR`; a second launch asks the first instance to show its
//! settings window and then exits.

#[cfg(windows)]
const MUTEX_NAME: &str = "Local\\DiarvoxDaemonMutex";
#[cfg(windows)]
const LEGACY_MUTEX_NAME: &str = "Local\\LocalDictationDaemonMutex";

#[cfg(windows)]
pub(crate) fn ensure_single_instance() -> bool {
    if !create_named_mutex(MUTEX_NAME) {
        return false;
    }
    if !create_named_mutex(LEGACY_MUTEX_NAME) {
        eprintln!("Close the old app instance before launching Diarvox.");
        return false;
    }
    true
}

#[cfg(windows)]
fn create_named_mutex(name: &str) -> bool {
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;

    unsafe {
        let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        let handle = CreateMutexW(None, false, windows::core::PCWSTR(wide.as_ptr()))
            .expect("CreateMutexW failed");
        // HANDLE is Copy; the mutex lives for the process lifetime (no CloseHandle on drop).
        let _ = handle;
        GetLastError() != ERROR_ALREADY_EXISTS
    }
}

#[cfg(not(windows))]
pub(crate) fn ensure_single_instance() -> bool {
    unix::ensure_single_instance()
}

#[cfg(not(windows))]
pub(crate) fn start_single_instance_listener(show: impl Fn() + Send + 'static) {
    unix::start_listener(show);
}

#[cfg(windows)]
pub(crate) fn start_single_instance_listener(_show: impl Fn() + Send + 'static) {}

#[cfg(not(windows))]
mod unix {
    use std::io::{Read, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, OnceLock};
    use std::time::Duration;

    static LISTENER: OnceLock<Mutex<Option<UnixListener>>> = OnceLock::new();

    pub(super) fn ensure_single_instance() -> bool {
        let path = socket_path();
        if notify_existing(&path) {
            return false;
        }

        let _ = std::fs::remove_file(&path);
        match UnixListener::bind(&path) {
            Ok(listener) => {
                restrict_permissions(&path);
                let _ = LISTENER.set(Mutex::new(Some(listener)));
                true
            }
            Err(error) => {
                if notify_existing(&path) {
                    return false;
                }
                eprintln!("warning: single-instance socket unavailable: {error}");
                true
            }
        }
    }

    pub(super) fn start_listener(show: impl Fn() + Send + 'static) {
        let Some(listener) = LISTENER
            .get()
            .and_then(|slot| slot.lock().ok().and_then(|mut guard| guard.take()))
        else {
            return;
        };

        let result = std::thread::Builder::new()
            .name("single-instance".into())
            .spawn(move || loop {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let mut request = [0u8; 32];
                        let _ = stream.read(&mut request);
                        show();
                    }
                    Err(error) => {
                        eprintln!("single-instance accept failed: {error}");
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            });
        if let Err(error) = result {
            eprintln!("failed to start single-instance listener: {error}");
        }
    }

    fn notify_existing(path: &Path) -> bool {
        let Ok(mut stream) = UnixStream::connect(path) else {
            return false;
        };
        let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
        stream.write_all(b"show\n").is_ok()
    }

    fn restrict_permissions(path: &Path) {
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }

    fn socket_path() -> PathBuf {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute() && path.is_dir());
        let user = std::env::var("USER")
            .or_else(|_| std::env::var("LOGNAME"))
            .unwrap_or_else(|_| "default".into());
        socket_path_from(runtime, &user)
    }

    fn socket_path_from(runtime: Option<PathBuf>, user: &str) -> PathBuf {
        let dir = runtime.unwrap_or_else(std::env::temp_dir);
        dir.join(format!("diarvox-{}.sock", sanitize(user)))
    }

    fn sanitize(value: &str) -> String {
        value
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn socket_path_uses_runtime_dir_and_sanitizes_user() {
            let path = socket_path_from(Some(PathBuf::from("/run/user/1000")), "a/b c");
            assert_eq!(path, PathBuf::from("/run/user/1000/diarvox-a_b_c.sock"));
        }

        #[test]
        fn socket_path_falls_back_to_temp_dir() {
            let path = socket_path_from(None, "alice");
            assert_eq!(path, std::env::temp_dir().join("diarvox-alice.sock"));
        }

        #[test]
        fn notify_existing_should_signal_a_listening_socket() {
            let unique = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "diarvox-notify-test-{}-{unique}.sock",
                std::process::id()
            ));
            let _ = std::fs::remove_file(&path);
            let listener = UnixListener::bind(&path).expect("bind test socket");

            let reader = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().expect("accept test connection");
                let mut request = [0u8; 32];
                let count = stream.read(&mut request).expect("read request");
                String::from_utf8_lossy(&request[..count]).to_string()
            });

            assert!(notify_existing(&path));
            assert_eq!(reader.join().unwrap(), "show\n");
            let _ = std::fs::remove_file(&path);
        }
    }
}
