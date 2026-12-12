const std = @import("std");

fn countPrimes(alloc: std.mem.Allocator, n: usize) !i64 {
    const sv = try alloc.alloc(bool, n);
    defer alloc.free(sv);
    @memset(sv, true);
    var count: i64 = 0;
    var i: usize = 2;
    while (i < n) : (i += 1) {
        if (sv[i]) {
            count += 1;
            var j = i * 2;
            while (j < n) : (j += i) sv[j] = false;
        }
    }
    return count;
}

pub fn main() !void {
    const alloc = std.heap.c_allocator;
    var total: i64 = 0;
    var r: usize = 0;
    while (r < 20) : (r += 1) total += try countPrimes(alloc, 5000000);
    std.debug.print("{d}\n", .{total});
}
