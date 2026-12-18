//! A bounded, anonymous loopback runner. Neither a script nor a saved collection
//! can widen the destination set, turn on redirects, or supply client credentials.
use super::{Duration, Instant, LIMIT, Result, Value, json};
use reqwest::{Client, Method, Url, redirect::Policy};
use tokio::task::JoinSet;

fn destination(row: &Value) -> Result<(Method, Url)> {
    let method = match row["method"].as_str() {
        Some("GET") => Method::GET,
        Some("HEAD") => Method::HEAD,
        _ => return Err("Only GET and HEAD are supported".into()),
    };
    let url = Url::parse(row["url"].as_str().unwrap_or_default()).map_err(|_| "Invalid URL")?;
    if !matches!(url.scheme(), "http" | "https")
        || !matches!(url.host_str(), Some("127.0.0.1" | "[::1]"))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port() == Some(0)
    {
        return Err("Use a loopback URL without user information".into());
    }
    Ok((method, url))
}

fn users(profile: &str, max: usize, progress: f64) -> usize {
    let fraction = match profile {
        "ramp" => progress,
        "spike" => {
            if (0.4..0.6).contains(&progress) {
                1.0
            } else {
                0.0
            }
        }
        "peak" => (progress.min(1.0 - progress) * 4.0).clamp(0.0, 1.0),
        _ => 1.0,
    };
    (1 + (fraction * max as f64) as usize).min(max)
}

async fn sample(client: Client, method: Method, url: Url) -> Option<u16> {
    let mut res = client.request(method, url).send().await.ok()?;
    let mut remaining = LIMIT;
    while let Some(chunk) = res.chunk().await.ok()? {
        remaining = remaining.checked_sub(chunk.len())?;
    }
    Some(res.status().as_u16())
}

pub(super) async fn run(req: &Value, emit: &mut dyn FnMut(Value), start: Instant) -> Result<Value> {
    let seconds = req["seconds"]
        .as_u64()
        .filter(|v| (5..=120).contains(v))
        .ok_or("Invalid duration")?;
    let max = req["users"]
        .as_u64()
        .filter(|v| (1..=4).contains(v))
        .ok_or("Invalid concurrency")? as usize;
    let profile = req["profile"]
        .as_str()
        .filter(|v| matches!(*v, "fixed" | "ramp" | "spike" | "peak"))
        .ok_or("Invalid load profile")?;
    let rows = req["targets"]
        .as_array()
        .filter(|v| (1..=50).contains(&v.len()))
        .ok_or("Select 1–50 requests")?;
    // Validate the entire sequence before issuing the first request.
    let targets = rows.iter().map(destination).collect::<Result<Vec<_>>>()?;
    let client = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(3))
        .build()
        .map_err(|_| "Cannot create client")?;
    let mut pending = JoinSet::new();
    let mut next = vec![Some(start); max];
    let mut cursors = vec![0; max];
    let mut samples = Vec::new();
    let mut sent = 0;
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last_update = start;
    let mut delivered = 0;
    loop {
        tokio::select! {
            result = pending.join_next(), if !pending.is_empty() => {
                let (user, index, status, latency) = result.unwrap().map_err(|_|"Sample failed")?;
                next[user] = Some(Instant::now()+Duration::from_millis(250));
                samples.push(json!({"index":index,"user":user,"at":start.elapsed().as_millis(),"status":status,"latency":latency}));
            }
            _ = tick.tick() => {
                let elapsed = start.elapsed();
                let progress = elapsed.as_secs_f64()/seconds as f64;
                let active = users(profile,max,progress);
                if progress >= 1.0 || sent >= 1000 {
                    if pending.is_empty() { break; }
                } else {
                    for user in 0..active {
                        if sent >= 1000 || !next[user].is_some_and(|time|time <= Instant::now()) { continue; }
                        next[user] = None;
                        let index = cursors[user] % targets.len();
                        cursors[user] += 1;
                        sent += 1;
                        let (method,url) = targets[index].clone();
                        let client = client.clone();
                        pending.spawn(async move {
                            let began = Instant::now();
                            let status = sample(client,method,url).await;
                            (user,index,status,began.elapsed().as_secs_f64()*1000.0)
                        });
                    }
                }
                if last_update.elapsed() >= Duration::from_millis(500) {
                    emit(json!({"kind":"message","elapsed":elapsed.as_millis(),"users":active,"samples":&samples[delivered..]}));
                    delivered = samples.len();
                    last_update = Instant::now();
                }
            }
        }
    }
    Ok(json!({"elapsed":start.elapsed().as_millis(),"samples":samples,"capped":sent >= 1000}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restricts_the_entire_sequence_to_anonymous_local_reads() {
        for url in ["http://[::1]:8000/", "https://127.0.0.1:8080/a?b=1"] {
            assert!(destination(&json!({"method":"GET","url":url})).is_ok());
        }
        for url in [
            "http://127.0.0.1.example.org/",
            "http://127.0.0.1@example.org/",
            "http://user:pass@127.0.0.1/",
            "http://localhost:9000",
            "ftp://127.0.0.1/",
        ] {
            assert!(destination(&json!({"method":"HEAD","url":url})).is_err());
        }
        assert!(destination(&json!({"method":"POST","url":"http://127.0.0.1/"})).is_err());
    }
    #[test]
    fn load_shapes_are_bounded_and_distinct() {
        let series = |shape| [0.0, 0.25, 0.5, 0.75, 0.99].map(|p| users(shape, 4, p));
        assert_eq!(series("fixed"), [4, 4, 4, 4, 4]);
        assert_eq!(series("ramp"), [1, 2, 3, 4, 4]);
        assert_eq!(series("spike"), [1, 1, 4, 1, 1]);
        assert_eq!(series("peak"), [1, 4, 4, 4, 1]);
    }
}
