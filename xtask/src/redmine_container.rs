//! テスト用のRedmine containerを1回の実行で共有するため、起動から破棄までを管理する。

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::seed_redmine::{REDMINE_TUI_TEST_API_KEY, seed_redmine};

pub(crate) const BASE_URL_ENV: &str = "REDMINE_TUI_TEST_BASE_URL";
pub(crate) const PROJECT_NAME_ENV: &str = "REDMINE_TUI_TEST_PROJECT_NAME";
pub(crate) const COMPOSE_FILE_ENV: &str = "REDMINE_TUI_COMPOSE_FILE";

const READY_RETRIES: usize = 120;
const RETRY_INTERVAL: Duration = Duration::from_secs(1);

pub(crate) struct RedmineContainer {
    compose_file: PathBuf,
    project_name: String,
    port: u16,
}

impl RedmineContainer {
    pub(crate) fn start(compose_file: PathBuf) -> Result<Self, String> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|err| format!("system time is before Unix epoch: {err}"))?
            .as_nanos();
        let project_name = format!("redmine-tui-test-{}-{nanos}", std::process::id());

        let output = compose_command(&compose_file, &project_name)
            .arg("up")
            .arg("-d")
            .env("REDMINE_PORT", "0")
            .output()
            .map_err(|err| format!("failed to start docker compose up: {err}"))?;
        // upが途中で失敗しても作成済みのcontainerとvolumeを破棄できるよう、先にselfを作る。
        let mut container = Self {
            compose_file,
            project_name,
            port: 0,
        };
        if !output.status.success() {
            container.report_startup_failure();
            return Err(format!("docker compose up failed with {}", output.status));
        }

        // Redmineはmigration完了後にlistenを始めるため、応答を待ってからseedする。
        // migration中にseedが通ると、後続のmigrationが失敗してRedmineが起動しない。
        container
            .wait_until_ready()
            .inspect_err(|_| container.report_startup_failure())?;
        container.seed()?;
        container.clear_cache()?;
        Ok(container)
    }

    pub(crate) fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// テストプロセスへ接続先と再seedに必要な情報を渡す。
    pub(crate) fn apply_env(&self, command: &mut Command) {
        command
            .env(BASE_URL_ENV, self.base_url())
            .env(PROJECT_NAME_ENV, &self.project_name)
            .env(COMPOSE_FILE_ENV, &self.compose_file);
    }

    fn redmine_port(&self) -> Result<u16, String> {
        let output = compose_command(&self.compose_file, &self.project_name)
            .arg("port")
            .arg("redmine")
            .arg("3000")
            .output()
            .map_err(|err| format!("failed to start docker compose port: {err}"))?;
        if !output.status.success() {
            return Err(format!("docker compose port failed with {}", output.status));
        }
        let address = String::from_utf8_lossy(&output.stdout);
        address
            .trim()
            .rsplit(':')
            .next()
            .and_then(|port| port.parse().ok())
            .ok_or_else(|| "missing Redmine port".to_string())
    }

    fn seed(&self) -> Result<(), String> {
        seed_redmine(vec![
            "--compose-file".to_string(),
            self.compose_file.display().to_string(),
            "--project-name".to_string(),
            self.project_name.clone(),
        ])
    }

    fn clear_cache(&self) -> Result<(), String> {
        let output = compose_command(&self.compose_file, &self.project_name)
            .arg("exec")
            .arg("-T")
            .arg("redmine")
            .arg("sh")
            .arg("-lc")
            .arg("SECRET_KEY_BASE=\"$REDMINE_SECRET_KEY_BASE\" bundle exec rails runner 'Rails.cache.clear'")
            .output()
            .map_err(|err| format!("failed to start Redmine cache clear: {err}"))?;
        expect_success("Redmine cache clear", &output)
    }

    fn wait_until_ready(&mut self) -> Result<(), String> {
        let mut ports = Vec::new();
        let mut last_response = "no response".to_string();
        for _ in 0..READY_RETRIES {
            let response = self.redmine_port().and_then(|port| {
                if ports.last() != Some(&port) {
                    ports.push(port);
                }
                self.port = port;
                self.get_status("/issues/1.json")
            });
            match response {
                Ok(status) if status < 500 => return Ok(()),
                Ok(status) => last_response = format!("status {status}"),
                Err(err) => last_response = err,
            }
            sleep(RETRY_INTERVAL);
        }
        Err(format!(
            "Redmine did not become ready; published ports: {ports:?}; last response: {last_response}"
        ))
    }

    fn get_status(&self, path: &str) -> Result<u16, String> {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port))
            .map_err(|err| format!("failed to connect to Redmine: {err}"))?;
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .map_err(|err| format!("failed to set Redmine read timeout: {err}"))?;
        write!(
            stream,
            "GET {path} HTTP/1.0\r\nHost: 127.0.0.1\r\nX-Redmine-API-Key: {REDMINE_TUI_TEST_API_KEY}\r\n\r\n"
        )
        .map_err(|err| format!("failed to send request to Redmine: {err}"))?;
        let mut response = String::new();
        BufReader::new(stream)
            .read_line(&mut response)
            .map_err(|err| format!("failed to read Redmine response: {err}"))?;
        response
            .split_whitespace()
            .nth(1)
            .and_then(|status| status.parse().ok())
            .ok_or_else(|| "Redmine returned a malformed status line".to_string())
    }

    fn report_startup_failure(&self) {
        for service in ["db", "redmine"] {
            let restarts = self
                .restart_count(service)
                .map_or_else(|| "unknown".to_string(), |n| n.to_string());
            let logs = compose_command(&self.compose_file, &self.project_name)
                .args(["logs", "--tail=200", "--no-color", service])
                .output();
            let events = match logs {
                Ok(output) if output.status.success() => {
                    startup_events(&String::from_utf8_lossy(&output.stdout))
                }
                _ => vec!["logs unavailable"],
            };
            eprintln!("{service}: restarts={restarts}, events={events:?}");
        }
    }

    fn restart_count(&self, service: &str) -> Option<u32> {
        let ids = compose_command(&self.compose_file, &self.project_name)
            .args(["ps", "-aq", service])
            .output()
            .ok()?;
        let id = std::str::from_utf8(&ids.stdout).ok()?.lines().next()?;
        let output = Command::new("docker")
            .args(["inspect", "--format", "{{.RestartCount}}", id])
            .output()
            .ok()?;
        std::str::from_utf8(&output.stdout)
            .ok()?
            .trim()
            .parse()
            .ok()
    }

    fn logs(&self) -> String {
        match compose_command(&self.compose_file, &self.project_name)
            .arg("logs")
            .arg("--tail=200")
            .arg("redmine")
            .arg("db")
            .output()
        {
            Ok(output) => format!(
                "docker compose logs:\n{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ),
            Err(err) => format!("failed to collect docker compose logs: {err}"),
        }
    }

    pub(crate) fn report_failure(&self) {
        eprintln!("{}", self.logs());
    }
}

impl Drop for RedmineContainer {
    fn drop(&mut self) {
        let result = compose_command(&self.compose_file, &self.project_name)
            .arg("down")
            .arg("-v")
            .output();
        match result {
            Ok(output) if output.status.success() => {}
            Ok(output) => eprintln!(
                "docker compose down failed for {}: {}",
                self.project_name, output.status
            ),
            Err(err) => eprintln!(
                "failed to start docker compose down for {}: {err}",
                self.project_name
            ),
        }
    }
}

fn compose_command(compose_file: &Path, project_name: &str) -> Command {
    let mut command = Command::new("docker");
    command
        .arg("compose")
        .arg("-f")
        .arg(compose_file)
        .arg("-p")
        .arg(project_name);
    command
}

fn expect_success(name: &str, output: &Output) -> Result<(), String> {
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "{name} failed with status {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    ))
}

fn startup_events(logs: &str) -> Vec<&'static str> {
    const EVENTS: &[&str] = &[
        "Temporary server started",
        "Temporary server stopped",
        "port: 3306 ",
        "Access denied",
        "Connection refused",
        "Can't connect to MySQL server",
        "Listening on",
    ];
    logs.lines()
        .filter_map(|line| EVENTS.iter().copied().find(|event| line.contains(event)))
        .map(str::trim_end)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_events_exclude_credentials_and_unrecognized_lines() {
        let logs = "Temporary server started\npassword=secret\nAccess denied for user 'private'\nListening on http://private";
        assert_eq!(
            startup_events(logs),
            ["Temporary server started", "Access denied", "Listening on"]
        );
    }
}
