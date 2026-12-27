// The reference in Go: the rows of the picture are shared out among the
// processors.
package main

import (
	"bytes"
	"compress/zlib"
	"encoding/binary"
	"fmt"
	"hash/crc32"
	"math"
	"os"
	"regexp"
	"runtime"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
)

type vec struct{ x, y, z float64 }

func (a vec) add(b vec, k float64) vec { return vec{a.x + k*b.x, a.y + k*b.y, a.z + k*b.z} }
func (a vec) dot(b vec) float64        { return a.x*b.x + a.y*b.y + a.z*b.z }
func (a vec) unit() vec {
	n := math.Sqrt(a.dot(a))
	return vec{a.x / n, a.y / n, a.z / n}
}
func (a vec) cross(b vec) vec {
	return vec{a.y*b.z - a.z*b.y, a.z*b.x - a.x*b.z, a.x*b.y - a.y*b.x}
}

type light struct {
	at    vec
	power float64
}

type sphere struct {
	at     vec
	r      float64
	colour vec
	k      float64
}

type plane struct {
	y    float64
	a, b vec
	k    float64
}

type scene struct {
	w, h, n    int
	from, look vec
	t          float64
	background vec
	ambient    float64
	lights     []light
	spheres    []sphere
	planes     []plane
}

const eps = 1e-4

// hit finds the nearest thing closer than far: a sphere, a plane or neither.
func (s *scene) hit(o, d vec, far float64) (float64, *sphere, *plane) {
	var ball *sphere
	var floor *plane
	for i := range s.spheres {
		b := &s.spheres[i]
		oc := o.add(b.at, -1)
		half := oc.dot(d)
		q := half*half - (oc.dot(oc) - b.r*b.r)
		if q < 0 {
			continue
		}
		root := math.Sqrt(q)
		t := -half - root
		if t <= eps {
			t = -half + root
		}
		if t > eps && t < far {
			far, ball = t, b
		}
	}
	if math.Abs(d.y) >= 1e-9 {
		for i := range s.planes {
			t := (s.planes[i].y - o.y) / d.y
			if t > eps && t < far {
				far, ball, floor = t, nil, &s.planes[i]
			}
		}
	}
	return far, ball, floor
}

func (s *scene) colour(o, d vec, depth int) vec {
	t, ball, floor := s.hit(o, d, math.Inf(1))
	if ball == nil && floor == nil {
		return s.background
	}
	p := o.add(d, t)
	var n, c vec
	var k float64
	if ball != nil {
		n, c, k = p.add(ball.at, -1).unit(), ball.colour, ball.k
	} else {
		n, c, k = vec{0, 1, 0}, floor.a, floor.k
		if math.Mod(math.Floor(p.x)+math.Floor(p.z), 2) != 0 {
			c = floor.b
		}
	}
	if d.dot(n) > 0 {
		n = vec{-n.x, -n.y, -n.z}
	}
	sum := s.ambient
	for _, l := range s.lights {
		to := l.at.add(p, -1)
		far := math.Sqrt(to.dot(to))
		if far == 0 {
			continue
		}
		to = vec{to.x / far, to.y / far, to.z / far}
		if n.dot(to) <= 0 {
			continue
		}
		if _, b, f := s.hit(p, to, far); b == nil && f == nil {
			sum += l.power * n.dot(to)
		}
	}
	c = vec{c.x * sum, c.y * sum, c.z * sum}
	if k > 0 && depth < 4 {
		m := s.colour(p, d.add(n, -2*d.dot(n)), depth+1)
		c = vec{(1-k)*c.x + k*m.x, (1-k)*c.y + k*m.y, (1-k)*c.z + k*m.z}
	}
	return c
}

func level(c float64) byte {
	return byte(math.Floor(255*min(1, max(0, c)) + 0.5))
}

func (s *scene) row(y int, out []byte) {
	f := s.look.add(s.from, -1).unit()
	r := f.cross(vec{0, 1, 0}).unit()
	u := r.cross(f)
	n, w, h := float64(s.n), float64(s.w), float64(s.h)
	for x := 0; x < s.w; x++ {
		var c vec
		for j := 0; j < s.n; j++ {
			for i := 0; i < s.n; i++ {
				a := (2*(float64(x)+(float64(i)+0.5)/n)/w - 1) * s.t * w / h
				b := (1 - 2*(float64(y)+(float64(j)+0.5)/n)/h) * s.t
				c = c.add(s.colour(s.from, f.add(r, a).add(u, b).unit(), 0), 1)
			}
		}
		out[3*x], out[3*x+1], out[3*x+2] = level(c.x/(n*n)), level(c.y/(n*n)), level(c.z/(n*n))
	}
}

func bad(line int) {
	fmt.Fprintln(os.Stderr, "line", line)
	os.Exit(2)
}

var decimal = regexp.MustCompile(`^-?[0-9]+(\.[0-9]+)?$`)

// numbers reads the numbers of a line, each within its range; nil if one is not.
func numbers(words []string, ranges ...[2]float64) []float64 {
	if len(words) != len(ranges) {
		return nil
	}
	out := []float64{}
	for i, w := range words {
		v, err := strconv.ParseFloat(w, 64)
		if !decimal.MatchString(w) || err != nil || v < ranges[i][0] || v > ranges[i][1] {
			return nil
		}
		out = append(out, v)
	}
	return out
}

func parse(text string) *scene {
	s := &scene{n: 1}
	seen := map[string]bool{}
	lines := strings.Split(strings.TrimSuffix(text, "\n"), "\n")
	if text == "" {
		lines = nil
	}
	at, unit := [2]float64{-1000, 1000}, [2]float64{0, 1}
	for i, l := range lines {
		if l == "" || l[0] == '#' {
			continue
		}
		words := strings.Split(l, " ")
		word, rest := words[0], words[1:]
		var v []float64
		once := true
		switch word {
		case "size":
			v = numbers(rest, [2]float64{1, 4000}, [2]float64{1, 4000})
		case "samples":
			v = numbers(rest, [2]float64{1, 8})
		case "camera":
			v = numbers(rest, at, at, at, at, at, at, [2]float64{0.01, 100})
		case "background":
			v = numbers(rest, unit, unit, unit)
		case "ambient":
			v = numbers(rest, unit)
		default:
			once = false
			switch word {
			case "light":
				v = numbers(rest, at, at, at, [2]float64{0, 10})
			case "sphere":
				v = numbers(rest, at, at, at, [2]float64{0.001, 1000}, unit, unit, unit, unit)
			case "plane":
				v = numbers(rest, at, unit, unit, unit, unit, unit, unit, unit)
			}
		}
		if v == nil || once && seen[word] || (word == "size" || word == "samples") && strings.Contains(l, ".") {
			bad(i + 1)
		}
		seen[word] = true
		switch word {
		case "size":
			s.w, s.h = int(v[0]), int(v[1])
		case "samples":
			s.n = int(v[0])
		case "camera":
			s.from, s.look, s.t = vec{v[0], v[1], v[2]}, vec{v[3], v[4], v[5]}, v[6]
			if math.Abs(v[0]-v[3]) < 0.001 && math.Abs(v[2]-v[5]) < 0.001 {
				bad(i + 1)
			}
		case "background":
			s.background = vec{v[0], v[1], v[2]}
		case "ambient":
			s.ambient = v[0]
		case "light":
			s.lights = append(s.lights, light{vec{v[0], v[1], v[2]}, v[3]})
		case "sphere":
			s.spheres = append(s.spheres, sphere{vec{v[0], v[1], v[2]}, v[3], vec{v[4], v[5], v[6]}, v[7]})
		case "plane":
			s.planes = append(s.planes, plane{v[0], vec{v[1], v[2], v[3]}, vec{v[4], v[5], v[6]}, v[7]})
		}
		if len(s.lights)+len(s.spheres)+len(s.planes) > 1000 {
			bad(i + 1)
		}
	}
	if !seen["size"] || !seen["camera"] {
		bad(len(lines) + 1)
	}
	return s
}

func chunk(out *bytes.Buffer, kind string, data []byte) {
	body := append([]byte(kind), data...)
	binary.Write(out, binary.BigEndian, uint32(len(data)))
	out.Write(body)
	binary.Write(out, binary.BigEndian, crc32.ChecksumIEEE(body))
}

func main() {
	text, err := os.ReadFile(os.Args[1])
	if err != nil {
		bad(1)
	}
	s := parse(string(text))
	stride := 3*s.w + 1
	pixels := make([]byte, stride*s.h)
	var next atomic.Int64
	var wait sync.WaitGroup
	for range runtime.NumCPU() {
		wait.Add(1)
		go func() {
			defer wait.Done()
			for y := int(next.Add(1)) - 1; y < s.h; y = int(next.Add(1)) - 1 {
				s.row(y, pixels[y*stride+1:(y+1)*stride])
			}
		}()
	}
	wait.Wait()
	var out, data bytes.Buffer
	z := zlib.NewWriter(&data)
	z.Write(pixels)
	z.Close()
	out.WriteString("\x89PNG\r\n\x1a\n")
	size := binary.BigEndian.AppendUint32(binary.BigEndian.AppendUint32(nil, uint32(s.w)), uint32(s.h))
	chunk(&out, "IHDR", append(size, 8, 2, 0, 0, 0))
	chunk(&out, "IDAT", data.Bytes())
	chunk(&out, "IEND", nil)
	if err := os.WriteFile(os.Args[2], out.Bytes(), 0o644); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
