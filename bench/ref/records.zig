const std = @import("std");

const Acct = struct { id: i64, bal: i64 };

fn total(xs: []const Acct) i64 {
    var s: i64 = 0;
    for (xs) |a| {
        const b = a.bal;
        if (b > -1000000000 and b < 1000000000 and s > -1000000000000 and s < 1000000000000) s += b;
    }
    return s;
}

pub fn main() !void {
    const alloc = std.heap.c_allocator;
    const n: i64 = 100000;
    var xs: std.ArrayList(Acct) = .empty;
    defer xs.deinit(alloc);
    var i: i64 = 0;
    while (i < n) : (i += 1) try xs.append(alloc, .{ .id = i, .bal = @mod(i, 100) });
    var acc: i64 = 0;
    var r: usize = 0;
    while (r < 2000) : (r += 1) {
        for (xs.items) |*p| {
            var a = p.*;
            if (a.bal < 1000000) a.bal += 1;
            p.* = a;
        }
        const t = total(xs.items);
        if (acc < 1000000000000 and acc > -1000000000000 and t > -1000000000000 and t < 1000000000000) acc += t;
    }
    std.debug.print("{d}\n", .{acc});
}
