package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"strconv"
	"strings"
)

func record(i int) string {
	active := "false"
	if i%3 == 0 {
		active = "true"
	}
	return `{"id": ` + strconv.Itoa(i) + `, "name": "user ` + strconv.Itoa(i) + `", "active": ` + active +
		`, "score": ` + strconv.Itoa(i%97) + `.5, "tags": ["a", "bc", "d\u00e9f"], "parent": null}`
}

// An object that keeps its members in input order, as std/json does.
type member struct {
	key   string
	value any
}
type object []member

func decode(d *json.Decoder) any {
	t, _ := d.Token()
	switch t := t.(type) {
	case json.Delim:
		if t == '[' {
			var xs []any
			for d.More() {
				xs = append(xs, decode(d))
			}
			d.Token()
			return xs
		}
		var o object
		for d.More() {
			k, _ := d.Token()
			o = append(o, member{k.(string), decode(d)})
		}
		d.Token()
		return o
	default:
		return t
	}
}

func encode(b *bytes.Buffer, v any) {
	switch v := v.(type) {
	case []any:
		b.WriteByte('[')
		for i, x := range v {
			if i > 0 {
				b.WriteByte(',')
			}
			encode(b, x)
		}
		b.WriteByte(']')
	case object:
		b.WriteByte('{')
		for i, m := range v {
			if i > 0 {
				b.WriteByte(',')
			}
			encode(b, m.key)
			b.WriteByte(':')
			encode(b, m.value)
		}
		b.WriteByte('}')
	default:
		out, _ := json.Marshal(v)
		b.Write(out)
	}
}

func main() {
	var parts []string
	for i := 0; i < 2000; i++ {
		parts = append(parts, record(i))
	}
	doc := "[" + strings.Join(parts, ",\n ") + "]"
	ids, size := 0, 0
	for r := 0; r < 100; r++ {
		d := json.NewDecoder(strings.NewReader(doc))
		d.UseNumber()
		v := decode(d).([]any)
		for _, rec := range v {
			for _, m := range rec.(object) {
				if m.key == "id" {
					if n, err := m.value.(json.Number).Int64(); err == nil && n >= 0 && n <= 1000000 {
						ids += int(n)
					}
				}
			}
		}
		var b bytes.Buffer
		encode(&b, v)
		size += b.Len()
	}
	fmt.Println(ids)
	fmt.Println(size)
}
