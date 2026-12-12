fn count_primes(n: usize) -> i64 {
    let mut sv = vec![true; n];
    let mut count = 0;
    for i in 2..n {
        if sv[i] {
            count += 1;
            let mut j = i * 2;
            while j < n {
                sv[j] = false;
                j += i;
            }
        }
    }
    count
}

fn main() {
    let mut total = 0;
    for _ in 0..20 {
        total += count_primes(5000000);
    }
    println!("{total}");
}
