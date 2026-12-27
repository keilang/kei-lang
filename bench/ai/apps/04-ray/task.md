Write `ray`, a ray tracer that reads a scene and writes a picture.

    ray SCENE OUT

OUT is a PNG file: 8 bits per channel, RGB, not interlaced. Compressing the pixels is not required (deflate has stored blocks).

SCENE is a text file. Blank lines and lines that start with `#` mean nothing. Every other line is a word and numbers, separated by single spaces:

| Line | Meaning |
|---|---|
| `size W H` | size of the picture, integers from 1 to 4000; required, once |
| `samples N` | N * N rays for each pixel, an integer from 1 to 8; at most once, otherwise 1 |
| `camera PX PY PZ LX LY LZ T` | a camera at P that looks at L, with T the tangent of half of the vertical angle of view (0.01 to 100); required, once. P and L differ in x or z by at least 0.001 |
| `background R G B` | at most once, otherwise black |
| `ambient A` | from 0 to 1; at most once, otherwise 0 |
| `light X Y Z I` | a point light of intensity I, from 0 to 10 |
| `sphere X Y Z RADIUS R G B K` | RADIUS from 0.001 to 1000, reflecting the share K, from 0 to 1 |
| `plane Y R G B R2 G2 B2 K` | the horizontal plane at height Y, with a checkerboard of two colours |

Numbers are decimal, such as `2`, `-0.75` or `1.5`, and coordinates are from -1000 to 1000. Colours are from 0 to 1. There are at most 1000 lights, spheres and planes together. If the scene cannot be read or breaks any of this, the program writes nothing to OUT, writes `line N` (the first bad line; for a missing `size` or `camera`, the number of lines plus one) to standard error and ends with exit status 2.

The picture, computed with 64-bit floating point:

- f = normalize(L - P), r = normalize(f × (0, 1, 0)), u = r × f.
- The pixel in column x and row y (row 0 is the top) is the mean of the rays (i, j), with i and j from 0 to N - 1:
  a = (2 (x + (i + 0.5) / N) / W - 1) T W / H, b = (1 - 2 (y + (j + 0.5) / N) / H) T, direction normalize(f + a r + b u), starting at P.
- The mean is clamped to 0..1, and the byte is floor(255 c + 0.5).

The colour of a ray from o in direction d (of length 1), at depth 0 for the rays of the camera:

- It hits the nearest sphere or plane at a distance t > 0.0001. If there is none, the colour is the background.
- At p = o + t d, the normal n points out of a sphere and up from a plane, and is turned around if d · n > 0. A sphere has its colour. A plane has R G B where floor(p.x) + floor(p.z) is even, and R2 G2 B2 elsewhere. A ray with |d.y| < 0.000000001 does not hit a plane.
- c = colour * (A + the sum over the lights of I max(0, n · l)), where l is the direction from p to the light. A light counts only if the ray from p in direction l hits nothing at a distance greater than 0.0001 and less than that of the light.
- If K > 0 and the depth is less than 4, the colour is (1 - K) c + K (the colour of the ray from p in direction d - 2 (d · n) n, at depth + 1). Otherwise it is c.

The program uses all processors of the machine: a picture of 960 by 540 pixels with `samples 3` and 60 spheres takes less than 60 seconds of processor time in total, and on a machine with several processors clearly less time than that by the clock.
