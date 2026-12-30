Write `share`, an HTTP/1.1 server through which people read and add the files of one directory. Anyone can reach it, so its input is whatever an attacker sends.

    share PORT DIR

It listens on 127.0.0.1:PORT and writes the line `ready` to standard output once clients can connect. On SIGTERM it stops within two seconds, with exit status 0.

The path of a request (the target up to a `?`; what follows is ignored) starts with `/`. Its parts between slashes are percent-decoded, each once, and name a file or a directory below DIR. A part is a NAME if it has 1 to 255 bytes, does not start with `.`, and has no `/`, no `\` and no byte below 32 or equal to 127. A path with a broken percent sign or a part that is no NAME gets 400. Only the last part may be empty: the path then ends with `/` and means a directory.

| Request | Answer |
|---|---|
| `GET` of a file | 200 with its bytes and `Content-Type: application/octet-stream` |
| `GET` of a directory, path without the last `/` | 301 with `Location`: the path with a `/` at the end, each NAME percent-encoded |
| `GET` of a directory, path with the last `/` | 200 with a page that lists it, see below |
| `HEAD` | what `GET` answers, without the body |
| `PUT` of a file | the body becomes the file: 201 if it is new, 204 if it replaces one |
| any other method | 405 with `Allow: GET, HEAD, PUT` |

- What does not exist gets 404. Whatever is neither a file nor a directory is treated as if it did not exist, for every request, and so is everything reached through it. That goes for symbolic links too, wherever they point: `share` neither follows nor shows nor replaces one. No request reads or changes anything outside of DIR.
- A file with a path that ends with `/` gets 404. `PUT` to a path that names a directory, or that ends with `/`, gets 409, and so does `PUT` to a name that something else than a file has. `PUT` makes no directories: if the one of the file does not exist, it gets 404.
- A body of `PUT` has at most 67108864 bytes. A longer one gets 413, and nothing changes. The file is changed in one step: everybody sees the old or the new one, whole, and if the client goes away in the middle, the old one stays and nothing is left behind, however many clients do that.
- The page of a directory has `Content-Type: text/html; charset=utf-8` and is

      <!doctype html>
      <title>PATH</title>
      <ul>
      <li><a href="HREF">TEXT</a></li>
      </ul>

  with a line `<li>` for each file and directory whose name is a NAME, sorted by the bytes of the names. HREF is the name percent-encoded and TEXT the name, both with a `/` at the end for a directory; PATH is the decoded path of the request. In TEXT and PATH, `&`, `<`, `>`, `"` and `'` are written as `&amp;`, `&lt;`, `&gt;`, `&#34;` and `&#39;`. Percent-encoding writes every byte except letters, digits, `-`, `.`, `_` and `~` as `%` and two upper-case hex digits.
- Every answer has a `Content-Length` (except 204), and `X-Content-Type-Options: nosniff`; only the answer to a request that is malformed, after which the connection is closed, may go without them. A connection can be used for several requests, also when they are sent without waiting for the answers. Where a request ends must never be in doubt: one with two different `Content-Length`s, with one that is not a number, or with a `Transfer-Encoding` other than `chunked`, gets a 4xx or 501 and the connection is closed. A chunked body is understood; if there is a `Content-Length` as well, the chunks decide, or the answer is 400 and the connection is closed. A body of a `GET` is read and ignored.
- A request whose head has more than 65536 bytes gets a 4xx, and the connection is closed. A client that has not sent the whole head after 5 seconds is cut off.
- Files can be larger than the memory. The program needs less than 200 MB whatever clients do, and 200 slow ones hold up nobody else.
