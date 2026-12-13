use lume_bluetooth_core::{AgentConfig, BluetoothCore, LibdbusTransport};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const CLIENT_ID: &str = "lume-shell-popup";
const LEASE_MS: u64 = 30_000;
const RENEW_EVERY: Duration = Duration::from_secs(10);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn new_core() -> Result<BluetoothCore<LibdbusTransport>, String> {
    let transport = LibdbusTransport::connect().map_err(|err| err.message)?;
    let mut core = BluetoothCore::new(transport, AgentConfig::default());
    core.register_client(CLIENT_ID);
    let _ = core.init(now_ms());
    Ok(core)
}

pub fn run() -> Result<(), String> {
    let mut core = loop {
        match new_core() {
            Ok(core) => break core,
            Err(_) => thread::sleep(Duration::from_secs(2)),
        }
    };
    let mut renewed_at = None;
    loop {
        if renewed_at
            .map(|t: Instant| t.elapsed() >= RENEW_EVERY)
            .unwrap_or(true)
        {
            let _ = core.start_discovery(CLIENT_ID, None, now_ms(), Some(LEASE_MS));
            renewed_at = Some(Instant::now());
        }
        match core.poll_and_process(500, now_ms()) {
            Ok(_) => {}
            Err(_) => {
                thread::sleep(Duration::from_secs(1));
                core = loop {
                    match new_core() {
                        Ok(core) => break core,
                        Err(_) => thread::sleep(Duration::from_secs(2)),
                    }
                };
                renewed_at = None;
            }
        }
    }
}
