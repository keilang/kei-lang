use std::fmt::Write;

fn count_byte(s: &str, b: u8) -> i64 {
    s.bytes().filter(|&x| x == b).count() as i64
}

fn main() {
    let mut total: i64 = 0;
    for _ in 0..200 {
        let mut s = String::new();
        for i in 0..200000 {
            write!(s, "{i},").unwrap();
        }
        let c = count_byte(&s, b',');
        if total < 1000000000 && c < 1000000000 {
            total += c;
        }
    }
    println!("{total}");
}
