use std::path::Path;

use tokio::io::{AsyncRead, AsyncWrite};

pub trait Io: AsyncRead + AsyncWrite + Unpin + Send {}

impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

pub type Stream = Box<dyn Io>;

#[cfg(unix)]
mod imp {
    use super::*;
    use kchess_host::disk::IoResultExt as _;
    use tokio::net::{UnixListener, UnixStream};

    pub struct Listener {
        inner: UnixListener,
        uid: u32,
    }

    impl Listener {
        pub fn bind(path: &Path) -> std::io::Result<Listener> {
            std::fs::remove_file(path).ok_if_missing()?;
            let inner = UnixListener::bind(path)?;
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
            }
            Ok(Listener {
                inner,
                uid: rustix::process::getuid().as_raw(),
            })
        }

        pub async fn accept(&self) -> std::io::Result<(Stream, bool)> {
            let (stream, _) = self.inner.accept().await?;
            let same_user = stream
                .peer_cred()
                .is_ok_and(|credentials| credentials.uid() == self.uid);
            Ok((Box::new(stream), same_user))
        }
    }

    pub async fn connect(path: &Path) -> std::io::Result<Stream> {
        Ok(Box::new(UnixStream::connect(path).await?))
    }

    pub fn remove(path: &Path) {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::sync::Mutex;
    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};

    pub struct Listener {
        name: String,
        security: security::OwnerOnly,
        next: Mutex<Option<NamedPipeServer>>,
    }

    impl Listener {
        pub fn bind(path: &Path) -> std::io::Result<Listener> {
            let name = path.to_string_lossy().to_string();
            let security = security::OwnerOnly::new()?;
            let mut first = ServerOptions::new();
            first.first_pipe_instance(true).reject_remote_clients(true);
            let first = security.create(&first, &name)?;
            Ok(Listener {
                name,
                security,
                next: Mutex::new(Some(first)),
            })
        }

        fn instance(&self) -> std::io::Result<NamedPipeServer> {
            let mut options = ServerOptions::new();
            options.reject_remote_clients(true);
            self.security.create(&options, &self.name)
        }

        pub async fn accept(&self) -> std::io::Result<(Stream, bool)> {
            let server = self
                .next
                .lock()
                .map_err(|_| std::io::Error::other("the pipe is unavailable"))?
                .take();
            let server = match server {
                Some(server) => server,
                None => self.instance()?,
            };
            server.connect().await?;
            let following = self.instance()?;
            if let Ok(mut next) = self.next.lock() {
                *next = Some(following);
            }
            Ok((Box::new(server), true))
        }
    }

    pub async fn connect(path: &Path) -> std::io::Result<Stream> {
        let client = ClientOptions::new().open(path)?;
        if !security::owned_by_this_user(&client)? {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "the KChess core's pipe belongs to another user",
            ));
        }
        Ok(Box::new(client))
    }

    pub fn remove(_path: &Path) {}

    #[allow(unsafe_code)]
    mod security {
        use std::os::windows::io::{AsRawHandle, FromRawHandle as _, OwnedHandle};
        use std::ptr::null_mut;

        use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
        use windows_sys::Win32::Foundation::{HANDLE, HLOCAL, LocalFree};
        use windows_sys::Win32::Security::Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            GetSecurityInfo, SDDL_REVISION_1, SE_KERNEL_OBJECT,
        };
        use windows_sys::Win32::Security::{
            EqualSid, GetTokenInformation, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
            SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
        };
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

        struct Local(HLOCAL);

        impl Local {
            fn get(&self) -> HLOCAL {
                self.0
            }
        }

        impl Drop for Local {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    // SAFETY: allocated by the system for this `Local` alone, freed once.
                    unsafe { LocalFree(self.0) };
                }
            }
        }

        struct User {
            buffer: Vec<u64>,
        }

        impl User {
            fn current() -> std::io::Result<User> {
                let mut opened: HANDLE = null_mut();
                // SAFETY: `GetCurrentProcess` returns a pseudo-handle needing no close; `opened`
                // receives a handle `token` owns.
                if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut opened) } == 0 {
                    return Err(std::io::Error::last_os_error());
                }
                // SAFETY: `opened` is the open handle just returned, owned by nothing else.
                let token = unsafe { OwnedHandle::from_raw_handle(opened) };
                let mut length = 0u32;
                // SAFETY: a null buffer of length 0 asks only for the size needed.
                unsafe {
                    GetTokenInformation(
                        token.as_raw_handle(),
                        TokenUser,
                        null_mut(),
                        0,
                        &mut length,
                    )
                };
                let mut buffer = vec![0u64; (length as usize).div_ceil(8).max(1)];
                // SAFETY: `buffer` holds at least `length` bytes, aligned for `TOKEN_USER`.
                let read = unsafe {
                    GetTokenInformation(
                        token.as_raw_handle(),
                        TokenUser,
                        buffer.as_mut_ptr().cast(),
                        length,
                        &mut length,
                    )
                };
                if read == 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(User { buffer })
            }

            fn sid(&self) -> PSID {
                // SAFETY: `buffer` holds the `TOKEN_USER` written by `GetTokenInformation`.
                unsafe { (*self.buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid }
            }

            fn sid_text(&self) -> std::io::Result<String> {
                let mut text: *mut u16 = null_mut();
                // SAFETY: the SID is valid while `self` lives; `text` receives a string `_owned`
                // frees.
                if unsafe { ConvertSidToStringSidW(self.sid(), &mut text) } == 0 {
                    return Err(std::io::Error::last_os_error());
                }
                let _owned = Local(text.cast());
                let mut length = 0;
                // SAFETY: `text` is NUL-terminated.
                while unsafe { *text.add(length) } != 0 {
                    length += 1;
                }
                // SAFETY: `length` units precede the NUL.
                Ok(String::from_utf16_lossy(unsafe {
                    std::slice::from_raw_parts(text, length)
                }))
            }
        }

        pub(crate) struct OwnerOnly {
            descriptor: Local,
        }

        // SAFETY: the descriptor is immutable once made and only read by `create`.
        unsafe impl Send for OwnerOnly {}
        // SAFETY: as above.
        unsafe impl Sync for OwnerOnly {}

        impl OwnerOnly {
            pub(crate) fn new() -> std::io::Result<OwnerOnly> {
                let sid = User::current()?.sid_text()?;
                let sddl: Vec<u16> = format!("O:{sid}D:P(A;;GA;;;{sid})")
                    .encode_utf16()
                    .chain([0])
                    .collect();
                let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
                // SAFETY: `sddl` is NUL-terminated; `descriptor` receives memory `OwnerOnly` frees.
                let made = unsafe {
                    ConvertStringSecurityDescriptorToSecurityDescriptorW(
                        sddl.as_ptr(),
                        SDDL_REVISION_1,
                        &mut descriptor,
                        null_mut(),
                    )
                };
                if made == 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(OwnerOnly {
                    descriptor: Local(descriptor),
                })
            }

            pub(crate) fn create(
                &self,
                options: &ServerOptions,
                name: &str,
            ) -> std::io::Result<NamedPipeServer> {
                let mut attributes = SECURITY_ATTRIBUTES {
                    nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                    lpSecurityDescriptor: self.descriptor.get(),
                    bInheritHandle: 0,
                };
                // SAFETY: `attributes` and the descriptor it points to outlive the call, which
                // copies them into the new pipe.
                unsafe {
                    options.create_with_security_attributes_raw(name, (&raw mut attributes).cast())
                }
            }
        }

        pub(crate) fn owned_by_this_user(pipe: &impl AsRawHandle) -> std::io::Result<bool> {
            let user = User::current()?;
            let (mut owner, mut descriptor): (PSID, PSECURITY_DESCRIPTOR) =
                (null_mut(), null_mut());
            // SAFETY: the handle is open for the call (a client handle has READ_CONTROL);
            // `owner` points into `descriptor`, which `_owned` frees.
            let status = unsafe {
                GetSecurityInfo(
                    pipe.as_raw_handle(),
                    SE_KERNEL_OBJECT,
                    OWNER_SECURITY_INFORMATION,
                    &mut owner,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    &mut descriptor,
                )
            };
            let _owned = Local(descriptor);
            if status != 0 {
                return Err(std::io::Error::from_raw_os_error(status as i32));
            }
            // SAFETY: both SIDs are valid: `owner` while `_owned` lives, the user's while `user`
            // does.
            Ok(unsafe { EqualSid(owner, user.sid()) } != 0)
        }
    }
}

pub use imp::{Listener, connect, remove};

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_socket_path_that_cannot_be_cleared_names_why() {
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("core.sock");
        std::fs::create_dir(&path).expect("a folder in its place");
        let expected = std::fs::remove_file(&path).expect_err("not a file").kind();
        let error = Listener::bind(&path).err().expect("refused");
        assert_eq!(error.kind(), expected);
        assert_ne!(error.kind(), std::io::ErrorKind::AddrInUse);
    }
}
