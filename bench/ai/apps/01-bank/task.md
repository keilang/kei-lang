Write `bank`, a TCP server that keeps accounts and moves money between them.

    bank PORT

It listens on 127.0.0.1:PORT and writes the line `ready` to standard output once clients can connect. A client sends requests, one per line, and gets one line for each, in the order in which it sent them. Lines end with `\n`, and the words of a request are separated by one space.

| Request | Reply |
|---|---|
| `open ID AMOUNT` | `ok`, `exists` if there is such an account, `full` if there are 100000 accounts |
| `transfer FROM TO AMOUNT` | `ok`, `unknown` if one of the accounts does not exist, `short` if FROM has less than AMOUNT (nothing moves) |
| `balance ID` | the balance, or `unknown` |
| `total` | the sum of all balances |
| `stamp N SEED` | x after N steps of x = (x * 1103515245 + 12345) mod 2^31, starting with x = SEED |
| anything else | `error` |

- An ID has 1 to 32 letters (`a`-`z`, `A`-`Z`) and digits.
- Numbers are decimal digits only, at most 13 of them. An AMOUNT is at most 1000000000000; `open` takes 0, `transfer` needs at least 1. N is at most 2000000000 and SEED is less than 2^31. A request that breaks any of this gets `error`.
- A transfer from an account to itself is `ok` if the account has AMOUNT, and changes nothing.
- A line of more than 1000 bytes gets `error`, and the server closes that connection.

What matters besides the replies:

- Transfers are atomic. However many clients send them at once, money is never made or lost, no balance is ever negative, and `total` never sees half of a transfer.
- 500 clients can be connected at the same time.
- A client that sends half a line, sends nothing, or does not read its replies holds up nobody else. The server stops reading from a client that does not read its replies instead of storing ever more of them: it needs less than 256 MB of memory whatever clients do.
- `stamp` can take seconds. Other clients still get their replies within a tenth of a second meanwhile, and on a machine with several processors the stamps of two clients run at the same time.
- On SIGTERM the server stops within two seconds, with exit status 0.
