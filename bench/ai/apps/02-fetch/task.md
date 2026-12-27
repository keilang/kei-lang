Write `fetch`, a program that downloads many URLs at once and reports on each.

    fetch LIMIT TIMEOUT_MS TOTAL_MS FILE

FILE has one URL per line, at most 10000, each of the form `http://127.0.0.1:PORT/PATH`. For every URL the program sends an HTTP/1.1 `GET` for `/PATH` with the headers `Host` and `Connection: close` on a connection of its own, and reads the response. A response has either a `Content-Length` or a body that ends when the server closes the connection; it is never chunked. Bodies can be larger than the memory the program may use.

For each URL the program writes one line to standard output:

| Line | When |
|---|---|
| `STATUS BYTES SUM` | a complete response arrived: its status code, the length of its body, and the sum of the bytes of its body modulo 2^32 |
| `timeout` | an attempt took more than TIMEOUT_MS milliseconds, from starting to connect until the last byte of the body |
| `failed` | the server could not be reached, did not answer with HTTP, or closed the connection before the response was complete |
| `canceled` | the program was stopped before the URL had a result |

- The lines are in the order of FILE. Each is written, and flushed, as soon as it and all lines before it are known.
- URLs are started in the order of FILE. At most LIMIT connections (1 to 1000) are open at the same time, and as many as that are used while there is enough to do.
- An attempt that ends as `failed` or with status 503 is repeated up to two times: the second attempt starts 100 ms after the first ended, and the third 200 ms after the second ended (or as soon after that as LIMIT allows). The line is about the last attempt. While a URL waits for its next attempt it does not count towards LIMIT. A timeout is not repeated.
- When TOTAL_MS milliseconds have passed since the start, or on SIGTERM, the program stops: it drops what is under way, writes the lines that are missing (`canceled` for every URL without a result) and ends within half a second.
- The exit status is 3 if a line is `canceled`, otherwise 1 if one is `timeout` or `failed`, otherwise 0. With wrong arguments or a FILE that cannot be read or has a line of another form, it is 2 and nothing is written to standard output.
- The program needs less than 100 MB of memory.
