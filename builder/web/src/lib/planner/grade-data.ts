/** Display grades use a 100 m window within each continuous stretch of known terrain. */
export function profileGrades(samples: readonly { progress: number; height: number | null }[], totalKm: number): (number | null)[] {
    const grades = Array<number | null>(Math.max(0, samples.length - 1)).fill(null);
    if (totalKm <= 0) return grades;
    const distance = samples.map(sample => sample.progress * totalKm * 1000);
    let start = 0;
    while (start < samples.length) {
        if (samples[start].height === null) { start++; continue; }
        let end = start;
        while (end + 1 < samples.length && samples[end + 1].height !== null) end++;
        let left = start, right = start;
        function heightAt(index: number, at: number) {
            const next = Math.min(index + 1, end);
            const length = distance[next] - distance[index];
            return samples[index].height! + (length ? (at - distance[index]) / length : 0) * (samples[next].height! - samples[index].height!);
        }
        for (let i = start; i < end; i++) {
            if (distance[i + 1] <= distance[i]) continue;
            const middle = (distance[i] + distance[i + 1]) / 2;
            const from = Math.max(distance[start], middle - 50), to = Math.min(distance[end], middle + 50);
            while (left < end - 1 && distance[left + 1] <= from) left++;
            while (right < end - 1 && distance[right + 1] <= to) right++;
            // Short fragments cannot support a useful terrain grade estimate.
            if (to - from >= 20) grades[i] = (heightAt(right, to) - heightAt(left, from)) / (to - from) * 100;
        }
        start = end + 1;
    }
    return grades;
}

const band = (label: string, color: string, dark = color) => ({ label, color, dark });

/** The steepness bands, from the steepest descent through flat to the steepest climb, and Unknown last. Only flat and
 * Unknown differ between the light and the dark theme. */
export const gradeBands = [
    band('20%+', '#253f73'),
    band('15–20%', '#2a6f8f'),
    band('10–15%', '#3f9da3'),
    band('6–10%', '#7fc4ba'),
    band('3–6%', '#bfe0d6'),
    band('Flat · <3%', '#dfdcb4', '#57543e'),
    band('3–6%', '#f2dc5d'),
    band('6–10%', '#f4a81d'),
    band('10–15%', '#e8782a'),
    band('15–20%', '#c9401f'),
    band('20%+', '#7e1f2b'),
    band('Unknown', '#77746a', '#b8b5ac'),
];

export const gradeThresholds = [3, 6, 10, 15, 20];

/** The band of each of `count` equal columns of the stretch `from`–`to` of a profile: the band of `gradeBands` with the
 * most length in the column, or -1 where no segment with known heights reaches it. */
export function gradeColumns(samples: readonly { progress: number; height: number | null }[], grades: readonly (number | null)[],
    from: number, to: number, count: number): number[] {
    const width = (to - from) / count, length = new Float64Array(count * gradeBands.length);
    for (let i = 0; i < grades.length && width > 0; i++) {
        const a = samples[i], b = samples[i + 1];
        if (a.height === null || b.height === null) continue;
        const start = Math.max(from, a.progress), end = Math.min(to, b.progress), band = gradeBand(grades[i]);
        for (let column = Math.floor((start - from) / width); column < count && from + column * width < end; column++) {
            length[column * gradeBands.length + band] += Math.min(end, from + (column + 1) * width) - Math.max(start, from + column * width);
        }
    }
    return Array.from({ length: count }, (_, column) => {
        const bands = length.subarray(column * gradeBands.length, (column + 1) * gradeBands.length);
        const most = bands.indexOf(Math.max(...bands));
        return bands[most] > 0 ? most : -1;
    });
}

export function gradeBand(grade: number | null): number {
    if (grade === null || !Number.isFinite(grade)) return 11;
    const magnitude = Math.round(Math.abs(grade) * 10) / 10;
    let level = 0;
    while (level < gradeThresholds.length && magnitude >= gradeThresholds[level]) level++;
    return 5 + (grade < 0 ? -level : level);
}
