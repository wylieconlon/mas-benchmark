package main

import (
	"strings"
	"syscall"
)

func front(s string) string {
	return strings.ToLower(strings.TrimSuffix(strings.Split(s, " // ")[0], " Token"))
}
func same(a, b string) bool { return front(a) == front(b) }
func cpu() float64 {
	var r syscall.Rusage
	syscall.Getrusage(syscall.RUSAGE_SELF, &r)
	return float64(r.Utime.Sec+r.Stime.Sec) + float64(r.Utime.Usec+r.Stime.Usec)/1e6
}
