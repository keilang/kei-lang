package main

import "fmt"

type Person struct{ id, pay int }

type Team struct {
	people []Person
	raises int
}

type Company struct {
	teams  []Team
	raises int
}

func hire(teams, people int) Company {
	c := Company{teams: make([]Team, teams)}
	for t := range c.teams {
		c.teams[t].people = make([]Person, people)
		for i := range c.teams[t].people {
			c.teams[t].people[i] = Person{i, 1000}
		}
	}
	return c
}

func capped(a, b int) int {
	if -1000000000000 < a && a < 1000000000000 && -1000000000000 < b && b < 1000000000000 {
		return a + b
	}
	return a
}

func payroll(c *Company) int {
	sum := 0
	for _, team := range c.teams {
		for _, p := range team.people {
			sum = capped(sum, p.pay)
		}
		sum = capped(sum, team.raises)
	}
	return sum
}

func main() {
	c := hire(50, 1000)
	for i := 0; i < 2000000; i++ {
		t := i % 50
		p := i / 50 % 1000
		c.teams[t].people[p].pay = capped(c.teams[t].people[p].pay, i%7)
		c.teams[t].raises = capped(c.teams[t].raises, 1)
		c.raises = capped(c.raises, 1)
	}
	fmt.Println(payroll(&c))
	fmt.Println(c.raises)
}
