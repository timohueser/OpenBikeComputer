;// Runtime variants for the first look at the cost, before the engine has any switch.
(() => {
const tv = window.trailView;
window.variant = ({ scale, rate = 60 } = {}) => {
    window.renderScale = scale; tv.pacer.rate = rate;
    Object.defineProperty(tv, 'scaleNow', { configurable: true, get: () => tv.extras.debug === 'off' ? (window.renderScale ?? tv.scale) : 1 });
    return [window.renderScale ?? tv.scale, tv.pacer.rate];
};
return 1;
})()
;// Leaves parts of a frame out, to weigh them: names of the parts, or none for the whole frame.
(() => {
const tv = window.trailView, none = () => {};
const parts = { plants: [tv.instances, 'draw'], ground: [tv.terrain, 'once'], under: [tv.terrain, 'draw'], houses: [tv.houses, 'draw'], sky: [tv.sky, 'draw'], pools: [tv.lightPools, 'encode'] };
window.only = (...names) => without(...[...Object.keys(parts), 'place'].filter(k => !names.includes(k)));
window.without = (...names) => { for (const [k, [o, m]] of Object.entries(parts)) { if (names.includes(k)) o[m] = none; else delete o[m]; }
    if (names.includes('place')) tv.vegetation = () => none; else delete tv.vegetation; return names; };
return 1;
})()
;// The engine's own switch, in a build that has it.
window.motion = ({ scale = Infinity, rate = Infinity, shows = 1 } = {}) => { trailView.motion = { scale, rate, shows }; trailView.pacer.rate = 60; return 1; };
