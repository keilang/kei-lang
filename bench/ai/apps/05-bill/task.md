Write `bill`, a program that works out invoices, shares and savings to the last unit of a currency.

    bill FILE

FILE is a text file. Blank lines and lines that start with `#` mean nothing. Every other line is a word and its arguments, separated by single spaces.

A NUMBER is written in decimal: 1 to 12 digits, then optionally `.` and 1 to 6 digits, such as `0`, `007`, `1.50` or `999999999999.999999`. Only where it says so may a number have a `-` in front. A CURRENCY is `JPY` (no decimals), `USD` (2 decimals) or `KWD` (3 decimals). All calculations are exact, whatever the size of the results in between; a result is rounded only where it says "rounded", to the decimals of the currency. MODE says how:

| MODE | Rounding |
|---|---|
| `down` | towards zero |
| `half-up` | to the nearest, and away from zero if two are equally near |
| `half-even` | to the nearest, and to the one with an even last digit if two are equally near |

An amount is written with exactly the decimals of its currency, with no zeros in front except the one before the point, and never as minus zero: `0`, `-12`, `0.05`, `1200.00`.

**Invoices.** An invoice is several lines:

    invoice CURRENCY MODE
    item QUANTITY PRICE RATE
    item QUANTITY PRICE RATE DISCOUNT
    end

There may be any number of items, also none. QUANTITY is a NUMBER. PRICE is a NUMBER and may have a `-` (for something given back). RATE, the tax in percent, and DISCOUNT, also in percent, are NUMBERs from 0 to 100; no DISCOUNT means 0. An item costs QUANTITY * PRICE * (1 - DISCOUNT / 100), without tax. The program writes, for each tax rate in the invoice and from the lowest to the highest,

    tax RATE NET TAX

where S is the sum of the items with that rate, NET is S rounded, and TAX is S * RATE / 100 rounded. `8` and `8.0` are the same rate; it is written without zeros at the end of the decimals and without zeros in front, such as `8`, `0` or `7.25`. Then it writes `total T`, where T is the sum of all the NET and TAX that were written.

**Shares.** `split CURRENCY AMOUNT WEIGHT...` divides an amount among 1 to 1000 weights. AMOUNT is a NUMBER that has at most the decimals of the currency, and may have a `-`. The weights are NUMBERs, not all of them 0. Each share is AMOUNT * WEIGHT / (the sum of the weights), rounded `down`. The units of the currency that are then left over go, one each, to the shares that lost most by the rounding, and to the earlier one if two lost the same. The program writes `split` and the shares, separated by single spaces. Their sum is AMOUNT.

**Savings.** `savings CURRENCY MODE PRINCIPAL RATE MONTHS` puts PRINCIPAL, a NUMBER that has at most the decimals of the currency, into an account. RATE is the interest for a year in percent, a NUMBER from 0 to 100, and MONTHS is 1 to 1200, without a point. At the end of each month, BALANCE * RATE / 1200, rounded, is added to the balance. The program writes `savings BALANCE INTEREST`: the balance at the end and all the interest together.

If FILE cannot be read as described, the program writes nothing to standard output, writes `line N` (the first bad line; for an invoice without `end`, the number of lines plus one) to standard error and ends with exit status 2. Otherwise it writes the results in the order of FILE to standard output and ends with exit status 0.

An invoice with 200000 items takes less than 10 seconds.
