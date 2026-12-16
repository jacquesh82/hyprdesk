//! ConPTY, le pseudo-terminal de Windows.

use crate::{Foreground, Size, Spawn};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex, mpsc};
use windows_sys::Win32::Foundation::{INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::Console::{
    COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CREATE_UNICODE_ENVIRONMENT, CreateEventW, CreateProcessW, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, INFINITE, InitializeProcThreadAttributeList,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROCESS_INFORMATION,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, SetEvent, UpdateProcThreadAttribute,
    WaitForMultipleObjects, WaitForSingleObject,
};

/// Windows PowerShell, fourni avec Windows, puis le shell de commande système.
pub fn user_shell() -> PathBuf {
    if let Some(root) = std::env::var_os("SystemRoot") {
        let powershell =
            PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        if powershell.is_file() {
            return powershell;
        }
    }
    std::env::var_os("ComSpec")
        .filter(|s| !s.is_empty())
        .map_or_else(|| PathBuf::from("cmd.exe"), PathBuf::from)
}

pub struct Pty {
    reader: File,
    input: mpsc::Sender<Vec<u8>>,
    console: Arc<Mutex<Option<Console>>>,
    close: Arc<OwnedHandle>,
    process: Arc<OwnedHandle>,
    pid: u32,
    name: Option<String>,
}

impl Pty {
    pub fn spawn(spec: &Spawn) -> io::Result<Self> {
        let program = spec.program.clone().unwrap_or_else(user_shell);
        let (conin, mut writer) = pipe()?;
        let (reader, conout) = pipe()?;
        let close = Arc::new(close_event()?);
        let (input, incoming) = mpsc::channel::<Vec<u8>>();
        // Les deux canaux ConPTY sont bloquants. L'écriture et la lecture
        // avancent indépendamment de l'interface et l'une de l'autre.
        std::thread::Builder::new()
            .name("hyprterm-conpty-input".into())
            .spawn(move || {
                while let Ok(bytes) = incoming.recv() {
                    if writer.write_all(&bytes).is_err() {
                        break;
                    }
                }
            })?;
        let mut handle = 0;
        // SAFETY : les deux fichiers et le pointeur de sortie sont valides.
        check_hresult("CreatePseudoConsole", unsafe {
            CreatePseudoConsole(
                dimensions(spec.size),
                conin.as_raw_handle(),
                conout.as_raw_handle(),
                0,
                &mut handle,
            )
        })?;
        let console = Console(handle);
        drop(conin);
        drop(conout);
        let (process, pid) = match spawn_process(spec, &program, &console) {
            Ok(child) => child,
            Err(error) => {
                drop(reader);
                return Err(error);
            }
        };
        let process = Arc::new(process);
        let console = Arc::new(Mutex::new(Some(console)));
        let wait_console = Arc::clone(&console);
        let wait_process = Arc::clone(&process);
        let wait_close = Arc::clone(&close);
        let waiter = std::thread::Builder::new()
            .name("hyprterm-conpty-close".into())
            .spawn(move || {
                let handles = [wait_process.as_raw_handle(), wait_close.as_raw_handle()];
                // SAFETY : le processus et l'événement restent ouverts pendant l'attente.
                unsafe {
                    WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, INFINITE)
                };
                let console = wait_console.lock().unwrap().take();
                // Sur Windows < 24H2 cet appel peut attendre la vidange du tube.
                // La sortie est lue (ou fermée) pendant cet appel.
                drop(console);
            });
        if let Err(error) = waiter {
            drop(reader);
            return Err(error);
        }
        Ok(Self {
            reader,
            input,
            console,
            close,
            process,
            pid,
            name: program
                .file_stem()
                .map(|name| name.to_string_lossy().into_owned()),
        })
    }

    pub fn reader(&self) -> io::Result<File> {
        self.reader.try_clone()
    }

    pub fn write_all(&mut self, data: &[u8]) -> io::Result<()> {
        self.input
            .send(data.to_vec())
            .map_err(|_| io::ErrorKind::BrokenPipe.into())
    }

    pub fn resize(&self, size: Size) -> io::Result<()> {
        if let Some(console) = self.console.lock().unwrap().as_ref() {
            // SAFETY : la fermeture de la console est exclue par le verrou.
            check_hresult("ResizePseudoConsole", unsafe {
                ResizePseudoConsole(console.0, dimensions(size))
            })?;
        }
        Ok(())
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// La console ne le dit pas sous Windows.
    pub fn awaiting_password(&self) -> bool {
        false
    }

    pub fn foreground(&self) -> io::Result<Foreground> {
        // SAFETY : le handle de processus est ouvert pendant cet appel.
        match unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) } {
            WAIT_TIMEOUT => Ok(Foreground {
                pgid: self.pid as i32,
                name: self.name.clone(),
                cwd: None,
                echo_off: false,
            }),
            WAIT_OBJECT_0 => Err(io::ErrorKind::NotFound.into()),
            _ => Err(io::Error::last_os_error()),
        }
    }

    pub fn hangup(&self) -> io::Result<()> {
        // SAFETY : l'événement est ouvert et son handle n'est pas transféré.
        if unsafe { SetEvent(self.close.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        let _ = self.hangup();
    }
}

struct Console(HPCON);

impl Drop for Console {
    fn drop(&mut self) {
        // SAFETY : ce type possède la console et sa destruction est unique.
        unsafe { ClosePseudoConsole(self.0) };
    }
}

fn dimensions(size: Size) -> COORD {
    COORD {
        X: size.cols.clamp(1, i16::MAX as u16) as i16,
        Y: size.rows.clamp(1, i16::MAX as u16) as i16,
    }
}

fn check_hresult(operation: &str, result: i32) -> io::Result<()> {
    if result < 0 {
        return Err(io::Error::other(format!("{operation} (0x{result:08x})")));
    }
    Ok(())
}

fn pipe() -> io::Result<(File, File)> {
    let (mut read, mut write) = (null_mut(), null_mut());
    // SAFETY : les pointeurs de sortie sont valides. CreatePipe transfère
    // les deux handles à l'appelant en cas de succès.
    unsafe {
        if CreatePipe(&mut read, &mut write, null(), 0) == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((File::from_raw_handle(read), File::from_raw_handle(write)))
    }
}

fn close_event() -> io::Result<OwnedHandle> {
    // SAFETY : un événement anonyme et non héritable est créé pour ce processus.
    unsafe {
        let handle = CreateEventW(null(), 1, 0, null());
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedHandle::from_raw_handle(handle))
    }
}

struct Attributes {
    list: LPPROC_THREAD_ATTRIBUTE_LIST,
    // Win32 stocke la liste dans cette allocation alignée sur un pointeur.
    _storage: Vec<usize>,
}

impl Attributes {
    fn new(console: &Console) -> io::Result<Self> {
        let mut size = 0;
        // SAFETY : le premier appel demande la taille, le second initialise
        // un tampon alloué et aligné qui reste vivant jusqu'à Delete.
        unsafe {
            InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size);
            let mut storage = vec![0usize; size.div_ceil(size_of::<usize>())];
            let list = storage.as_mut_ptr().cast();
            if size == 0 || InitializeProcThreadAttributeList(list, 1, 0, &mut size) == 0 {
                return Err(io::Error::last_os_error());
            }
            let attributes = Self {
                list,
                _storage: storage,
            };
            if UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                console.0 as _,
                size_of::<HPCON>(),
                null_mut(),
                null(),
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(attributes)
        }
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY : la liste est initialisée et son allocation est encore vivante.
        unsafe { DeleteProcThreadAttributeList(self.list) };
    }
}

fn spawn_process(
    spec: &Spawn,
    program: &std::path::Path,
    console: &Console,
) -> io::Result<(OwnedHandle, u32)> {
    let relative_path = program.components().count() > 1 && program.is_relative();
    let program = match (&spec.cwd, relative_path) {
        (Some(cwd), true) => cwd.join(program),
        _ => program.to_path_buf(),
    };
    let mut command = Vec::new();
    quote_argument(program.as_os_str(), &mut command)?;
    for arg in &spec.args {
        command.push(b' ' as u16);
        quote_argument(arg, &mut command)?;
    }
    command.push(0);
    let cwd = spec
        .cwd
        .as_ref()
        .map(|p| wide_nul(p.as_os_str()))
        .transpose()?;
    let environment = environment(spec)?;
    let attributes = Attributes::new(console)?;
    let mut info = STARTUPINFOEXW::default();
    info.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    info.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    info.StartupInfo.hStdInput = INVALID_HANDLE_VALUE;
    info.StartupInfo.hStdOutput = INVALID_HANDLE_VALUE;
    info.StartupInfo.hStdError = INVALID_HANDLE_VALUE;
    info.lpAttributeList = attributes.list;
    let mut child = PROCESS_INFORMATION::default();
    // SAFETY : les chaînes sont terminées par NUL, la ligne de commande
    // modifiable et la liste d'attributs vivante pendant CreateProcess.
    unsafe {
        if CreateProcessW(
            null(),
            command.as_mut_ptr(),
            null(),
            null(),
            0,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
            environment.as_ptr().cast(),
            cwd.as_ref().map_or(null(), |p| p.as_ptr()),
            &info.StartupInfo,
            &mut child,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        drop(OwnedHandle::from_raw_handle(child.hThread));
        Ok((
            OwnedHandle::from_raw_handle(child.hProcess),
            child.dwProcessId,
        ))
    }
}

fn wide_nul(value: &OsStr) -> io::Result<Vec<u16>> {
    let mut wide: Vec<_> = value.encode_wide().collect();
    if wide.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "NUL in Windows process argument",
        ));
    }
    wide.push(0);
    Ok(wide)
}

fn environment(spec: &Spawn) -> io::Result<Vec<u16>> {
    let mut vars: BTreeMap<_, _> = std::env::vars_os()
        .map(|(key, value)| (key.to_ascii_uppercase(), (key, value)))
        .collect();
    for key in &spec.env_remove {
        vars.remove(&key.to_ascii_uppercase());
    }
    for (key, value) in &spec.env {
        vars.insert(key.to_ascii_uppercase(), (key.clone(), value.clone()));
    }
    let mut block = Vec::new();
    for (mut key, value) in vars.into_values() {
        key.push("=");
        key.push(value);
        block.extend(wide_nul(&key)?);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    Ok(block)
}

/// Échappement des arguments selon les règles de la ligne de commande Win32.
fn quote_argument(arg: &OsStr, command: &mut Vec<u16>) -> io::Result<()> {
    const QUOTE: u16 = b'"' as u16;
    const SLASH: u16 = b'\\' as u16;
    let needs_quotes = arg.is_empty() || arg.encode_wide().any(|c| matches!(c, 9 | 32));
    if needs_quotes {
        command.push(QUOTE);
    }
    let mut slashes = 0;
    for c in arg.encode_wide() {
        match c {
            0 => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "NUL in Windows process argument",
                ));
            }
            SLASH => slashes += 1,
            _ => {
                command.extend(std::iter::repeat_n(SLASH, slashes));
                if c == QUOTE {
                    command.extend(std::iter::repeat_n(SLASH, slashes + 1));
                }
                command.push(c);
                slashes = 0;
            }
        }
    }
    command.extend(std::iter::repeat_n(
        SLASH,
        slashes * if needs_quotes { 2 } else { 1 },
    ));
    if needs_quotes {
        command.push(QUOTE);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::time::Duration;

    fn child(test: &str) -> Pty {
        Pty::spawn(&Spawn {
            program: Some(std::env::current_exe().unwrap()),
            args: ["--ignored", "--exact", "--nocapture", test]
                .map(Into::into)
                .to_vec(),
            env: vec![("HYPRTERM_TEST_CONPTY".into(), "ready".into())],
            cwd: Some(std::env::temp_dir()),
            size: Size {
                rows: 24,
                cols: 80,
                ..Size::default()
            },
            ..Spawn::default()
        })
        .unwrap()
    }

    fn read_until_end(pty: &Pty) -> mpsc::Receiver<String> {
        let mut reader = pty.reader().unwrap();
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let mut output = Vec::new();
            reader.read_to_end(&mut output).unwrap();
            let _ = send.send(String::from_utf8_lossy(&output).into_owned());
        });
        receive
    }

    #[test]
    #[ignore = "programme enfant du test ConPTY"]
    fn child_echo() {
        assert_eq!(
            std::env::var("HYPRTERM_TEST_CONPTY").as_deref(),
            Ok("ready")
        );
        let cwd = std::env::current_dir().unwrap().canonicalize().unwrap();
        assert_eq!(cwd, std::env::temp_dir().canonicalize().unwrap());
        let mut line = String::new();
        std::io::stdin().read_line(&mut line).unwrap();
        println!("reçu={}", line.trim_end());
    }

    #[test]
    fn conpty_lit_ecrit_et_ferme_a_la_sortie() {
        let mut pty = child("windows::tests::child_echo");
        let output = read_until_end(&pty);
        pty.resize(Size {
            rows: 30,
            cols: 100,
            ..Size::default()
        })
        .unwrap();
        pty.write_all(b"bonjour\r").unwrap();
        let output = output.recv_timeout(Duration::from_secs(15)).unwrap();
        assert!(output.contains("reçu=bonjour"), "{output:?}");
    }

    #[test]
    #[ignore = "programme enfant du test ConPTY"]
    fn child_wait() {
        println!("HYPRTERM_TEST_READY");
        std::thread::sleep(Duration::from_secs(60));
    }

    #[test]
    fn conpty_ferme_un_programme_actif() {
        use std::io::{BufRead, BufReader};

        let pty = child("windows::tests::child_wait");
        let reader = pty.reader().unwrap();
        let (ready, wait) = mpsc::channel();
        let (done, output) = mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(reader);
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() != 0 {
                if line.contains("HYPRTERM_TEST_READY") {
                    let _ = ready.send(());
                    break;
                }
                line.clear();
            }
            io::copy(&mut reader, &mut io::sink()).unwrap();
            let _ = done.send(());
        });
        wait.recv_timeout(Duration::from_secs(15)).unwrap();
        pty.hangup().unwrap();
        output.recv_timeout(Duration::from_secs(15)).unwrap();
        // SAFETY : le pseudo-terminal possède toujours le handle.
        assert_eq!(
            unsafe { WaitForSingleObject(pty.process.as_raw_handle(), 15_000) },
            WAIT_OBJECT_0
        );
    }
}
