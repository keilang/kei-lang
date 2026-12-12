#[derive(Clone, Copy)]
struct Acct {
    #[allow(dead_code)]
    id: i64,
    bal: i64,
}

fn total(xs: &[Acct]) -> i64 {
    let mut s: i64 = 0;
    for a in xs {
        let b = a.bal;
        if b > -1000000000 && b < 1000000000 && s > -1000000000000 && s < 1000000000000 {
            s += b;
        }
    }
    s
}

fn main() {
    let n = 100000;
    let mut xs = Vec::new();
    for i in 0..n {
        xs.push(Acct { id: i, bal: i % 100 });
    }
    let mut acc: i64 = 0;
    for _ in 0..2000 {
        for k in 0..xs.len() {
            let mut a = xs[k];
            if a.bal < 1000000 {
                a.bal += 1;
            }
            xs[k] = a;
        }
        let t = total(&xs);
        if acc < 1000000000000 && acc > -1000000000000 && t > -1000000000000 && t < 1000000000000 {
            acc += t;
        }
    }
    println!("{acc}");
}
