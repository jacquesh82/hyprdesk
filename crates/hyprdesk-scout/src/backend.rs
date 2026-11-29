use std::{
    io,
    process::{Output, Stdio},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
};
use zeroize::Zeroizing;

#[derive(Clone, Default)]
pub struct Password(Zeroizing<String>);

impl Password {
    pub fn new(value: String) -> Self {
        Self(Zeroizing::new(value))
    }
    pub fn get(&self) -> &str {
        self.0.as_str()
    }
}

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Password([redacted])")
    }
}

pub struct Answers {
    pub user: Option<String>,
    pub domain: String,
    pub password: Password,
}

pub async fn run(
    command: Command,
    seconds: u64,
    limit: usize,
    answers: Option<Answers>,
) -> Result<Output, String> {
    run_with_stdin(command, Some(seconds), limit, answers, None).await
}

pub async fn run_with_secret(
    command: Command,
    seconds: u64,
    password: Password,
) -> Result<Output, String> {
    run_with_stdin(
        command,
        Some(seconds),
        4096,
        None,
        Some(password.get().as_bytes()),
    )
    .await
}

pub async fn run_with_input(
    command: Command,
    seconds: Option<u64>,
    limit: usize,
    input: &[u8],
) -> Result<Output, String> {
    run_with_stdin(command, seconds, limit, None, Some(input)).await
}

async fn run_with_stdin(
    mut command: Command,
    seconds: Option<u64>,
    limit: usize,
    answers: Option<Answers>,
    input: Option<&[u8]>,
) -> Result<Output, String> {
    let program = command
        .as_std()
        .get_program()
        .to_string_lossy()
        .into_owned();
    let mut process = command
        .stdin(if answers.is_some() || input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("{program} · {e}"))?;
    let mut stdout = process.stdout.take().ok_or("Missing stdout pipe")?;
    let stderr = process.stderr.take().ok_or("Missing stderr pipe")?;
    let mut stdin = process.stdin.take();
    let output = async {
        if let Some(input) = input
            && let Some(mut writer) = stdin.take()
        {
            writer.write_all(input).await?;
        }
        let read_stdout = async {
            let mut output = Vec::new();
            let mut buf = [0; 4096];
            let mut answered = 0_u8;
            let mut prompt_start = 0;
            loop {
                let len = stdout.read(&mut buf).await?;
                if len == 0 {
                    return Ok(output);
                }
                if output.len() + len > limit {
                    return Err(io::Error::other("Command output limit"));
                }
                output.extend_from_slice(&buf[..len]);
                if let (Some(answers), Some(writer)) = (&answers, &mut stdin) {
                    let line = output[prompt_start..]
                        .rsplit(|byte| *byte == b'\n')
                        .next()
                        .unwrap_or_default();
                    let prompt = if line == b"User: "
                        || (line.starts_with(b"User [") && line.ends_with(b"]: "))
                    {
                        Some((1, answers.user.as_deref().unwrap_or("")))
                    } else if line == b"Domain: "
                        || (line.starts_with(b"Domain [") && line.ends_with(b"]: "))
                    {
                        Some((2, answers.domain.as_str()))
                    } else if line == b"Password: " {
                        Some((4, answers.password.get()))
                    } else {
                        None
                    };
                    if line == b"Choice: " || prompt.is_some_and(|(bit, _)| answered & bit != 0) {
                        // EOF rejects certificate exceptions and repeated authentication.
                        stdin.take();
                    } else if let Some((bit, text)) = prompt {
                        writer.write_all(text.as_bytes()).await?;
                        writer.write_all(b"\n").await?;
                        answered |= bit;
                        prompt_start = output.len();
                    }
                }
            }
        };
        let read_stderr = async {
            let mut bytes = Vec::new();
            stderr.take(4097).read_to_end(&mut bytes).await?;
            bytes.truncate(4096);
            Ok(bytes)
        };
        let (status, stdout, stderr) = tokio::try_join!(process.wait(), read_stdout, read_stderr)?;
        Ok::<_, io::Error>(Output {
            status,
            stdout,
            stderr,
        })
    };
    let output = if let Some(seconds) = seconds {
        tokio::time::timeout(Duration::from_secs(seconds), output)
            .await
            .map_err(|_| format!("{program} · Timeout / Délai dépassé"))?
    } else {
        output.await
    };
    output.map_err(|e| format!("{program} · {e}"))
}

pub fn checked(output: Output) -> Result<Vec<u8>, String> {
    if output.status.success() {
        return Ok(output.stdout);
    }
    let message = String::from_utf8_lossy(&output.stderr);
    let message = message.trim();
    Err(if message.is_empty() {
        output.status.to_string()
    } else {
        message.into()
    })
}
