Change `market`, a program on which people trade shares. The program is at the end of this text, and it does what the first part says. Make it do what the second part says as well. What the second part does not mention stays as it is.

## What the program does

It reads commands from standard input, one per line, and writes one line for each to standard output, until the input ends. It takes no arguments and ends with exit status 0.

| Command | Reply |
|---|---|
| `deposit WHO AMOUNT` | `ok`; `limit` if all money together (that of the accounts and the fees) would be more than 10^18 |
| `grant WHO SHARE QTY` | gives WHO that many shares: `ok`; `limit` if there would be more than 10^18 shares of SHARE together |
| `buy WHO SHARE QTY PRICE` | the number of the order and its trades, or `short` |
| `sell WHO SHARE QTY PRICE` | the same |
| `cancel N` | `ok`, or `unknown` if there is no open order N |
| `money WHO` | two numbers: all money of WHO, and what is free of it |
| `shares WHO SHARE` | two numbers: all shares of that kind WHO has, and what is free of them |
| `book SHARE` | the best open buy order and the best open sell order |
| `fees` | the sum of all fees so far |
| `begin` | `ok`, or `limit` if 100 transactions are open |
| `commit` | `ok`, or `none` if no transaction is open |
| `rollback` | the same |
| anything else | `error` |

- WHO and SHARE are names of 1 to 16 letters (`a`-`z`, `A`-`Z`) and digits. An account that has received nothing has 0 of everything. Words are separated by one space.
- Numbers are whole, written with 1 to 16 decimal digits and nothing else. An AMOUNT is 1 to 10^15, a QTY or a PRICE 1 to 10^9. A command that breaks any of this gets `error` and changes nothing.
- **Orders.** `buy` offers to buy QTY shares for at most PRICE each, `sell` to sell them for at least PRICE each. A new order trades at once with open orders of the other side for the same SHARE as long as their prices allow it: with the best price first, and among equal prices with the oldest order first. Each trade is at the price of the order that was already open. What is left of the new order then stays open. An order that is accepted gets the next number: 1, 2, 3 and so on. An account can trade with itself like with any other.
- The reply to an order is its number, followed by ` QTY@PRICE` for each trade in the order in which they happened: `7 100@25 50@26`.
- **Fees.** In every trade the seller gets QTY × PRICE. The buyer pays that and a fee of 0.37 % of it, rounded down to a whole number.
- **What is free.** An open buy order holds back the money that it may still need: what is left of its QTY × its PRICE, and the fee of 0.37 % on that amount, rounded down. An open sell order holds back the shares that are left. The rest is free. An order is `short`, and nothing happens, if it would have to hold back more than what is free before it trades.
- `book` writes two words: for the best price of the open buy orders (the highest) and that of the open sell orders (the lowest) `QTY@PRICE`, where QTY is what all open orders at that price have left together, or `-` if there is none.
- **Transactions.** `begin` starts a transaction, also inside another one. `rollback` undoes everything since the last `begin` that has not ended, as if those commands had never been given: money, shares, orders, their numbers and their places in line, and fees. `commit` ends that transaction and keeps what was done; if it was inside another one, that one can still undo it.
- With 20000 open orders and 2000 accounts, 10000 commands of any kind take less than ten seconds.

## What it should do as well

| Command | Reply |
|---|---|
| `rate R` | `ok` |
| `time T` | `ok`, or `late` if the clock is later than T already |
| `buy WHO SHARE QTY PRICE T`, `sell WHO SHARE QTY PRICE T` | as without T, or `late` if the clock is at T or later |
| `amend N QTY PRICE` | the number of the order and its trades, `unknown` if there is no open order N, or `short` |

- R is 0 to 1000, and T is 1 to 10^15. Numbers are written as before.
- **The rate of the fee.** `rate R` sets the fee for orders that are placed from now on to R hundredths of a percent. It is 37 at the start. An order keeps the rate with which it was placed. The fee of a trade, and what an open buy order holds back, go by the rate of the buy order.
- **Orders that end.** `time T` sets the clock, which is at 0 at the start. A `buy` or `sell` with a time T makes an order that is open only until the clock is at T or later. Then it ends as if it had been cancelled. An order that is `late` gets no number.
- **Changing an order.** `amend` changes what is left of an open order to QTY, and its price to PRICE. If the price stays the same and QTY is not more than what is left, the order keeps its place in line and its rate. Otherwise it is as if the order were cancelled and placed again at that moment, with the rate of now: it goes to the end of the line, and trades if it can. In both cases it keeps its number and the time when it ends. If the account has not enough for the new order, even without what the old one holds back, the reply is `short`, and the order stays as it was, in its place.
- `rollback` undoes these commands like all others: the rate, the clock, and the orders that ended or were changed.
- The time limit for 10000 commands holds for these commands too.
