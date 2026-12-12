const std = @import("std");

fn countByte(s: []const u8, b: u8) i64 {
    var c: i64 = 0;
    for (s) |x| {
        if (x == b) c += 1;
    }
    return c;
}

pub fn main() !void {
    const alloc = std.heap.c_allocator;
    var total: i64 = 0;
    var r: usize = 0;
    while (r < 200) : (r += 1) {
        var s: std.ArrayList(u8) = .empty;
        defer s.deinit(alloc);
        var i: i64 = 0;
        var buf: [24]u8 = undefined;
        while (i < 200000) : (i += 1) {
            const d = try std.fmt.bufPrint(&buf, "{d},", .{i});
            try s.appendSlice(alloc, d);
        }
        const c = countByte(s.items, ',');
        if (total < 1000000000 and c < 1000000000) total += c;
    }
    std.debug.print("{d}\n", .{total});
}
