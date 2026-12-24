//! D-Bus for callers that wait. One small runtime of our own carries every connection, so a paste or a question about
//! the window in front works from any thread, inside the app's runtime or not.

use std::future::Future;
use std::sync::OnceLock;
use std::sync::mpsc::sync_channel;
use std::time::Duration;

use anyhow::{Context, anyhow};
use tokio::runtime::{Builder, Runtime};
use vf_core::Result;
use zbus::Connection;

fn runtime() -> Result<&'static Runtime> {
    static RT: OnceLock<std::io::Result<Runtime>> = OnceLock::new();
    RT.get_or_init(|| Builder::new_multi_thread().worker_threads(1).thread_name("vf-dbus").enable_all().build())
        .as_ref()
        .map_err(|e| anyhow!("no runtime for D-Bus: {e}"))
}

pub(crate) fn spawn(work: impl Future<Output = ()> + Send + 'static) {
    match runtime() {
        Ok(rt) => drop(rt.spawn(work)),
        Err(e) => log::warn!("{e:#}"),
    }
}

/// Runs `work` and waits for it, but no longer than `cap`. Then `work` is dropped where it stands.
pub(crate) fn wait<T: Send + 'static>(
    cap: Duration,
    work: impl Future<Output = Result<T>> + Send + 'static,
) -> Result<T> {
    let (tx, rx) = sync_channel(1);
    runtime()?.spawn(async move {
        let got = tokio::time::timeout(cap, work).await;
        tx.send(got.unwrap_or_else(|_| Err(anyhow!("no answer within {cap:?}")))).ok();
    });
    // The sender goes away without a word only if `work` panicked.
    rx.recv().context("the D-Bus task ended early")?
}

/// Which session bus: the user's, or one a test has started.
#[derive(Debug, Clone, Default)]
pub(crate) struct Bus(pub Option<String>);

impl Bus {
    pub async fn connect(&self) -> Result<Connection> {
        Ok(match &self.0 {
            Some(address) => zbus::connection::Builder::address(address.as_str()).build().await?,
            None => Connection::session().await?,
        })
    }
}

/// A bus of the test's own, with nothing on it.
#[cfg(test)]
pub(crate) mod testing {
    use super::Bus;
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};

    pub struct Private {
        daemon: Child,
        pub bus: Bus,
    }

    impl Private {
        pub fn start() -> Private {
            let mut daemon = Command::new("dbus-daemon")
                .args(["--session", "--nofork", "--print-address=1"])
                .stdout(Stdio::piped())
                .spawn()
                .expect("dbus-daemon");
            let mut address = String::new();
            BufReader::new(daemon.stdout.take().unwrap()).read_line(&mut address).unwrap();
            Private { daemon, bus: Bus(Some(address.trim().to_owned())) }
        }
    }

    impl Drop for Private {
        fn drop(&mut self) {
            self.daemon.kill().ok();
            self.daemon.wait().ok();
        }
    }
}
