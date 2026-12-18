/** A route section is measured on the full line, in kilometres.
 * @param {[number, number]} range
 * @param {string} [part]
 * @returns {[number, number]}
 */
export function partOf([from, to], part) {
  const length = to - from, edge = Math.min(12, length * .2);
  if (part === 'start') return [from, from + edge];
  if (part === 'end') return [to - edge, to];
  return part === 'middle' ? [from + length * .3, from + length * .7] : [from, to];
}
