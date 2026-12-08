// What the rock faces' placement (place.wgsl), their relief (relief.wgsl) and their colour (shade.wgsl) share.
// #include patch.wgsl
// #include ../ground/look.wgsl

// The habit of the rock at a point of LOD space, from the ground cell of a level or coarser.
fn habit_at(s: vec2f, level: u32) -> Habit {
    if (faces.habit >= 0.0) {
        return HABITS[min(u32(faces.habit), 5u)];
    }
    let cell = cell_at(s, level);
    return HABITS[min(u32(rule(cell.b, slot_hardness() + i32(cell.g)).z + 0.5), 5u)];
}
