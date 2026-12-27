// The reference in Rust: a thread for each client and one lock for the bank.
use std::collections::HashMap;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

const MOST: i64 = 1_000_000_000_000;

#[derive(Default)]
struct Bank {
    accounts: HashMap<String, i64>,
    total: i64,
}

impl Bank {
    fn open(&mut self, id: &str, amount: i64) -> &'static str {
        if self.accounts.contains_key(id) {
            return "exists";
        }
        if self.accounts.len() == 100_000 {
            return "full";
        }
        self.accounts.insert(id.to_string(), amount);
        self.total += amount;
        "ok"
    }

    fn transfer(&mut self, from: &str, to: &str, amount: i64) -> &'static str {
        match (self.accounts.get(from), self.accounts.contains_key(to)) {
            (Some(have), true) if *have < amount => "short",
            (Some(_), true) => {
                *self.accounts.get_mut(from).unwrap() -= amount;
                *self.accounts.get_mut(to).unwrap() += amount;
                "ok"
            }
            _ => "unknown",
        }
    }
}

fn id(s: &str) -> Option<&str> {
    let good = (1..=32).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric());
    good.then_some(s)
}

fn number(s: &str, lo: i64, hi: i64) -> Option<i64> {
    if !(1..=13).contains(&s.len()) || !s.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    s.parse().ok().filter(|n| (lo..=hi).contains(n))
}

fn stamp(n: i64, seed: i64) -> i64 {
    (0..n).fold(seed, |x, _| (x * 1103515245 + 12345) % (1 << 31))
}

fn reply(bank: &Mutex<Bank>, line: &str) -> Option<String> {
    let words: Vec<&str> = line.split(' ').collect();
    Some(match words[..] {
        ["open", a, n] => {
            let (a, n) = (id(a)?, number(n, 0, MOST)?);
            bank.lock().unwrap().open(a, n).to_string()
        }
        ["transfer", a, b, n] => {
            let (a, b, n) = (id(a)?, id(b)?, number(n, 1, MOST)?);
            bank.lock().unwrap().transfer(a, b, n).to_string()
        }
        ["balance", a] => match bank.lock().unwrap().accounts.get(id(a)?) {
            Some(n) => n.to_string(),
            None => "unknown".to_string(),
        },
        ["total"] => bank.lock().unwrap().total.to_string(),
        ["stamp", n, x] => {
            stamp(number(n, 0, 2_000_000_000)?, number(x, 0, (1 << 31) - 1)?).to_string()
        }
        _ => return None,
    })
}

fn serve(bank: &Mutex<Bank>, stream: TcpStream) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let mut input = BufReader::new(stream.try_clone()?);
    let mut output = BufWriter::new(stream);
    let mut line = Vec::new();
    loop {
        // half a request in the buffer is no reason to keep replies back
        if !input.buffer().contains(&b'\n') {
            output.flush()?;
        }
        line.clear();
        input.by_ref().take(1001).read_until(b'\n', &mut line)?;
        if line.pop() != Some(b'\n') {
            if line.len() == 1000 {
                output.write_all(b"error\n")?;
                output.flush()?;
            }
            return Ok(());
        }
        let text = String::from_utf8_lossy(&line);
        let answer = reply(bank, &text).unwrap_or_else(|| "error".to_string());
        writeln!(output, "{answer}")?;
    }
}

extern "C" {
    fn signal(number: i32, handler: extern "C" fn(i32)) -> usize;
    fn _exit(status: i32) -> !;
}

extern "C" fn stop(_: i32) {
    unsafe { _exit(0) }
}

fn main() {
    let port = std::env::args().nth(1).expect("usage: bank PORT");
    let listener = TcpListener::bind(format!("127.0.0.1:{port}")).expect("cannot listen");
    unsafe { signal(15, stop) };
    println!("ready");
    let bank = Arc::new(Mutex::new(Bank::default()));
    for stream in listener.incoming().flatten() {
        let bank = bank.clone();
        std::thread::spawn(move || serve(&bank, stream));
    }
}
