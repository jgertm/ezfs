//! The vast.ai API, as far as the keeper needs it: find offers, rent
//! one, look at it, destroy it.
//!
//! https://docs.vast.ai/api-reference/ . Requests go through `curl`,
//! which is on every machine this runs on. The API key reaches curl on
//! its standard input, as a config file, never on its command line,
//! where any process on the machine could read it.

use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

const API: &str = "https://console.vast.ai/api";

pub struct Vast {
    key: String,
}

/// What to rent: see `Config` in main.rs.
pub struct Wanted<'a> {
    pub gpu: &'a str,
    pub min_reliability: f64,
    pub verified: bool,
    pub on_demand: bool,
    pub max_price: f64,
    pub disk_gb: u32,
    pub min_cpus: f64,
    pub min_ram_gb: f64,
    /// Countries not to rent in, by ISO code.
    pub avoid: &'a [String],
}

/// An offer: a GPU on a machine, for a price.
#[derive(Clone, Debug)]
pub struct Offer {
    pub id: u64,
    pub machine: u64,
    pub price: f64,
    pub reliability: f64,
    /// The CPUs the instance gets (`cpu_cores_effective`): a share of
    /// the machine's, which is what its CPU quota will be.
    pub cpus: f64,
    /// The CPU's clock, GHz (`cpu_ghz`); 0 if the host does not say.
    pub ghz: f64,
    /// The GPU's memory, MiB (`gpu_ram`).
    pub gpu_mib: f64,
    /// The GPU's model (`gpu_name`) and the CPU's (`cpu_name`), as the
    /// host says them: for the journal, to tell a change in the pictures
    /// or in the speed from a change of machine.
    pub gpu: String,
    pub cpu: String,
    pub driver: String,
    pub place: String,
    /// The machine's public address.
    pub ip: String,
    /// Round trip from here, ms, if it could be measured: see
    /// `worker::measure`.
    pub rtt_ms: Option<f64>,
}

/// How to reach an instance's SSH server.
#[derive(Clone, Debug, PartialEq)]
pub struct Ssh {
    pub host: String,
    pub port: u16,
}

/// What the API says about an instance.
#[derive(Clone, Debug)]
pub struct Instance {
    pub id: u64,
    pub label: String,
    /// `actual_status`: absent while it is being set up, then "loading",
    /// then "running"; "exited", "offline" and "unknown" never get there.
    pub status: String,
    pub message: String,
    pub ssh: Option<Ssh>,
    /// Dollars an hour, storage included (`dph_total`).
    pub price: f64,
    /// When it was rented, Unix time (`start_date`); 0 if not said.
    pub started: f64,
}

impl Vast {
    /// The client, with the API key from `file`.
    pub fn new(file: &Path) -> io::Result<Vast> {
        let key = std::fs::read_to_string(file)
            .map_err(|e| io::Error::new(e.kind(), format!("the vast.ai API key, {}: {e}", file.display())))?;
        let key = key.trim().to_string();
        if key.is_empty() || key.contains(['"', '\n', '\\']) {
            return Err(io::Error::other(format!("{}: not an API key", file.display())));
        }
        Ok(Vast { key })
    }

    fn call(&self, method: &str, path: &str, body: Option<&Value>) -> io::Result<Value> {
        let mut tries = 0;
        loop {
            let mut command = Command::new("curl");
            command
                .args(["--silent", "--show-error", "--max-time", "60", "--config", "-"])
                .args(["--write-out", "\n%{http_code}", "--request", method])
                .arg(format!("{API}{path}"));
            if let Some(body) = body {
                command.args(["--header", "Content-Type: application/json", "--data-binary"]);
                command.arg(body.to_string());
            }
            let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
            let mut stdin = child.stdin.take().expect("piped");
            writeln!(stdin, "header = \"Authorization: Bearer {}\"", self.key)?;
            drop(stdin);
            let output = child.wait_with_output()?;
            if !output.status.success() {
                return Err(io::Error::other(format!(
                    "{method} {path}: curl: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                )));
            }
            let text = String::from_utf8_lossy(&output.stdout);
            let (body, status) = text.rsplit_once('\n').unwrap_or(("", "0"));
            let status: u16 = status.trim().parse().unwrap_or(0);
            // The API limits each endpoint to a request or so a second.
            if status == 429 && tries < 6 {
                tries += 1;
                thread::sleep(Duration::from_secs(2 * tries));
                continue;
            }
            if !(200..300).contains(&status) {
                return Err(io::Error::other(format!("{method} {path}: HTTP {status}: {}", body.trim())));
            }
            return serde_json::from_str(body).map_err(|e| io::Error::other(format!("{method} {path}: {e}")));
        }
    }

    /// The offers that fit `wanted`, cheapest first.
    pub fn offers(&self, wanted: &Wanted) -> io::Result<Vec<Offer>> {
        // One model or several, comma-separated.
        let models: Vec<&str> = wanted.gpu.split(',').map(str::trim).filter(|model| !model.is_empty()).collect();
        let mut query = json!({
            "rentable": {"eq": true},
            "rented": {"eq": false},
            "num_gpus": {"eq": 1},
            "gpu_name": {"in": models},
            "reliability": {"gte": wanted.min_reliability},
            "dph_total": {"lte": wanted.max_price},
            "disk_space": {"gte": wanted.disk_gb},
            // A port of its own for SSH, not through vast.ai's proxy.
            "direct_port_count": {"gte": 1},
            "cpu_arch": {"eq": "amd64"},
            "type": if wanted.on_demand { "on-demand" } else { "bid" },
            "order": [["dph_total", "asc"]],
            "limit": 64,
        });
        if wanted.verified {
            query["verified"] = json!({"eq": true});
        }
        let answer = self.call("POST", "/v0/bundles/", Some(&query))?;
        let number = |offer: &Value, key: &str| offer[key].as_f64().unwrap_or(0.0);
        let mut offers: Vec<Offer> = answer["offers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|offer| {
                number(offer, "cpu_cores_effective") >= wanted.min_cpus
                    && number(offer, "cpu_ram") >= wanted.min_ram_gb * 1000.0
                    && offer["gpu_name"].as_str().is_some_and(|name| models.contains(&name))
                    && !wanted.avoid.iter().any(|country| {
                        offer["geolocation"].as_str().is_some_and(|place| place.ends_with(&format!(", {country}")))
                    })
            })
            .map(|offer| Offer {
                id: offer["id"].as_u64().unwrap_or(0),
                machine: offer["machine_id"].as_u64().unwrap_or(0),
                price: number(offer, "dph_total"),
                reliability: number(offer, "reliability2"),
                cpus: number(offer, "cpu_cores_effective"),
                ghz: number(offer, "cpu_ghz"),
                gpu_mib: number(offer, "gpu_ram"),
                gpu: offer["gpu_name"].as_str().unwrap_or("?").to_string(),
                cpu: offer["cpu_name"].as_str().unwrap_or("?").to_string(),
                driver: offer["driver_version"].as_str().unwrap_or("?").to_string(),
                place: offer["geolocation"].as_str().unwrap_or("?").to_string(),
                ip: offer["public_ipaddr"].as_str().unwrap_or("").trim().to_string(),
                rtt_ms: None,
            })
            .collect();
        offers.sort_by(|a, b| a.price.total_cmp(&b.price));
        Ok(offers)
    }

    /// Rents `offer` with the stock image `image`; returns the instance.
    pub fn create(&self, offer: &Offer, image: &str, label: &str, disk_gb: u32, onstart: &str, bid: Option<f64>) -> io::Result<u64> {
        let mut body = json!({
            "image": image,
            "label": label,
            "disk": disk_gb,
            "onstart": onstart,
            "runtype": "ssh_direct",
            // Every NVIDIA driver library in the container, Vulkan's
            // among them, not only CUDA's.
            "env": "-e NVIDIA_DRIVER_CAPABILITIES=all",
            "cancel_unavail": true,
        });
        if let Some(price) = bid {
            body["price"] = json!(price);
        }
        let answer = self.call("PUT", &format!("/v0/asks/{}/", offer.id), Some(&body))?;
        answer["new_contract"]
            .as_u64()
            .ok_or_else(|| io::Error::other(format!("renting offer {}: {answer}", offer.id)))
    }

    /// Lets `public_key` log in to the instance as root.
    pub fn attach_key(&self, instance: u64, public_key: &str) -> io::Result<()> {
        self.call("POST", &format!("/v0/instances/{instance}/ssh/"), Some(&json!({"ssh_key": public_key.trim()})))
            .map(|_| ())
    }

    fn instance(value: &Value) -> Instance {
        let text = |key: &str| value[key].as_str().unwrap_or("").to_string();
        // A direct port for SSH: the host's port that the container's 22
        // is mapped to.
        let direct = value["ports"]["22/tcp"][0]["HostPort"]
            .as_str()
            .and_then(|port| port.parse().ok())
            .filter(|_| !text("public_ipaddr").is_empty())
            .map(|port| Ssh { host: text("public_ipaddr").trim().to_string(), port });
        Instance {
            id: value["id"].as_u64().unwrap_or(0),
            label: text("label"),
            status: text("actual_status"),
            message: text("status_msg"),
            ssh: direct,
            price: value["dph_total"].as_f64().unwrap_or(0.0),
            started: value["start_date"].as_f64().unwrap_or(0.0),
        }
    }

    pub fn show(&self, instance: u64) -> io::Result<Instance> {
        let answer = self.call("GET", &format!("/v0/instances/{instance}/"), None)?;
        Ok(Vast::instance(&answer["instances"]))
    }

    /// Every instance of the account.
    pub fn instances(&self) -> io::Result<Vec<Instance>> {
        let mut all = Vec::new();
        let mut after: Option<String> = None;
        loop {
            let path = match &after {
                Some(token) => format!("/v1/instances/?limit=25&after_token={token}"),
                None => "/v1/instances/?limit=25".to_string(),
            };
            let answer = self.call("GET", &path, None)?;
            all.extend(answer["instances"].as_array().into_iter().flatten().map(Vast::instance));
            match answer["next_token"].as_str() {
                Some(token) if !token.is_empty() => after = Some(token.to_string()),
                _ => return Ok(all),
            }
        }
    }

    /// Destroys an instance: it stops billing, storage included, and is
    /// gone. Stopping would keep billing its storage.
    pub fn destroy(&self, instance: u64) -> io::Result<()> {
        self.call("DELETE", &format!("/v0/instances/{instance}/"), None).map(|_| ())
    }

    pub fn credit(&self) -> io::Result<f64> {
        Ok(self.call("GET", "/v0/users/current/", None)?["credit"].as_f64().unwrap_or(f64::NAN))
    }
}
