<script lang="ts">
    import picture from '../../assets/ride/leader.webp';
    import Switch from '../../lib/ui/Switch.svelte';
    import { radioKey } from '../../lib/ui/Segmented.svelte';
    import { RANGES, settings } from '../../lib/settings/settings.svelte';
    import type { RideSession } from '../../lib/trailview/ride/session.svelte';
    import { IDS, LIMITS, planOf, type Numbers, type WorkoutId } from '../../lib/trailview/ride/workouts';
    import Stepper from './Stepper.svelte';
    import { bars, ROWS, spanText, WORDS, zoneColour } from './workout';

    /** The workouts from light to all out, with what the chosen one asks for and the rider ahead. `onThreshold` takes the threshold power that most of them are set from. */
    let { session, adjusting, onThreshold }: { session: RideSession; adjusting: boolean; onThreshold: (watts: number) => void } = $props();

    const WATTS_STEP = 5, REST_STEP_S = 30, SHORT_STEP_S = 5;
    const choice = $derived(session.choice), plan = $derived(session.workout), words = $derived(WORDS[plan.id]);
    const asks = $derived(!settings.ftp && !plan.test);
    const all = $derived(new Map(IDS.map(id => [id, planOf({ ...choice, id }, settings.ftp?.value)])));
    const order = ROWS.flatMap(({ ids }) => ids);
    let group: HTMLElement;
    const pick = (id: WorkoutId) => session.train({ id });

    interface Field { label: string; text: string; key: keyof Numbers; step(by: number): number }
    const fields = $derived.by((): Field[] => {
        const { id, ftp, numbers: { rounds, seconds, rest, share, top } } = plan, list: Field[] = [], watts = Math.round(share * ftp / WATTS_STEP) * WATTS_STEP;
        const often: Field = { label: id === 'tired' || id === 'spark' ? 'Sprints' : 'Rounds', text: String(rounds), key: 'rounds', step: by => rounds + by };
        if (id === 'pyramid') list.push({ label: 'Longest round', text: spanText(top * 60), key: 'top', step: by => top + by });
        else if (id !== 'light') list.push(often);
        if (['blocks', 'eights', 'short', 'long', 'tired'].includes(id)) list.push({ label: 'Each', text: spanText(seconds), key: 'seconds', step: by => seconds + by * (seconds < 60 || seconds === 60 && by < 0 ? SHORT_STEP_S : 60) });
        if (!['short', 'long', 'pyramid'].includes(id)) list.push({ label: id === 'light' ? 'At most' : 'At', text: `${watts}\u00a0W`, key: 'share', step: by => (watts + by * WATTS_STEP) / ftp });
        if (rest && id !== 'spark' && id !== 'tired') list.push({ label: 'Easy between', text: spanText(rest), key: 'rest', step: by => rest + by * REST_STEP_S });
        return list;
    });
    const move = ({ key, step }: Field, by: number) => {
        const next = step(by), [low, high] = LIMITS[key];
        return next < low || next > high ? undefined : () => session.train({ own: { ...choice.own, [plan.id]: { ...choice.own[plan.id], [key]: next } } });
    };
    function keys(event: KeyboardEvent) {
        radioKey(event, order.indexOf(plan.id), order.length, i => {
            pick(order[i]);
            group.querySelectorAll<HTMLElement>('[role="radio"]')[i].focus();
        });
    }
</script>

{#snippet profile(id: WorkoutId, width: number, height: number)}<svg viewBox={`0 0 ${width} ${height}`} preserveAspectRatio="none" aria-hidden="true">{#each bars(all.get(id)!, width, height) as { effort, path } (effort)}<path d={path} fill={zoneColour(effort)} />{/each}</svg>{/snippet}

<div class="menu">
    <!-- svelte-ignore a11y_interactive_supports_focus -->
    <div class="list" role="radiogroup" aria-label="Workout" bind:this={group} onkeydown={keys}>
        {#each ROWS as { name, good, ids, bars: sign } (name)}
            <div class="head">
                <span class="sign" aria-hidden="true">{#each [0, 1, 2, 3] as i (i)}<i style:height={`${sign[i]?.[1] ?? 6 + 4 * i}px`} style:background={sign[i] && zoneColour(sign[i][0])}></i>{/each}</span>
                <div><h3>{name}</h3><p>{good}</p></div>
            </div>
            {#each ids as id (id)}
                <button type="button" class="obc-key tile" role="radio" aria-checked={id === plan.id} tabindex={id === plan.id ? 0 : -1} onclick={() => pick(id)}>
                    {@render profile(id, 44, 26)}<span><b>{WORDS[id].name}</b><small>{WORDS[id].tag(all.get(id)!)}</small></span>
                </button>
            {/each}
        {/each}
    </div>
    <div class="detail">
        <div class="words">
            <h3>{words.name}</h3>
            {#if asks}
                <label class="ask"><span class="obc-field"><input type="number" inputmode="numeric" min={RANGES.ftp.min} max={RANGES.ftp.max} placeholder="–" aria-label="Threshold power in watts" onchange={event => onThreshold(event.currentTarget.valueAsNumber)} />W</span>
                    <span><strong>Your threshold power</strong> is the most that you can hold for an hour.</span></label>
                <p class="soft">You do not know it? <button type="button" onclick={() => pick('ramp')}>Ride the ramp test</button></p>
            {:else if adjusting && !plan.test}
                <div class="fields">{#each fields as field (field.key)}<div><span aria-hidden="true">{field.label}</span><Stepper label={field.label} text={field.text} width="84px" less={move(field, -1)} more={move(field, 1)} /></div>{/each}</div>
            {:else}<p>{words.recipe(plan)}</p><p class="soft">{words.why}</p>{/if}
        </div>
        {#if session.leads}<div class="switch"><Switch label="A rider ahead of you" bind:checked={() => choice.leader, leader => session.train({ leader })} /></div>{/if}
        <div class="picture">{#if session.leads && choice.leader}<img src={picture} alt="" width="320" height="127" />{:else}{@render profile(plan.id, 340, 110)}{/if}</div>
        <p>{session.leads && choice.leader ? words.leader(plan) : 'You see your target, the time left and the round.'}</p>
    </div>
</div>

<style>
    .menu {
        display: flex;
        gap: 20px;
    }
    .list {
        display: grid;
        flex: 1;
        grid-template-columns: 180px minmax(0, 1fr) minmax(0, 1fr);
        align-content: space-between;
        align-items: center;
        gap: 8px 10px;
    }
    .head {
        display: flex;
        gap: 10px;
    }
    .sign {
        display: flex;
        flex: none;
        align-items: flex-end;
        gap: 2px;
        height: 20px;
    }
    .sign i {
        box-sizing: border-box;
        width: 5px;
        border: 1px solid var(--ink);
        background: var(--panel);
    }
    h3, p {
        margin: 0;
    }
    h3 {
        font: 700 16px/21px var(--sans);
    }
    p {
        font-size: 15px;
        line-height: 21px;
        text-wrap: pretty;
    }
    .head p {
        color: var(--ink-soft);
        font-size: 14px;
        line-height: 18px;
    }
    .soft {
        color: var(--ink-soft);
    }
    .tile.obc-key {
        justify-content: flex-start;
        gap: 10px;
        height: 50px;
        padding: 0 10px;
        text-align: left;
    }
    .tile.obc-key[aria-checked='true'] {
        border-color: var(--ink);
        background: color-mix(in srgb, var(--amber) 16%, var(--panel));
    }
    .tile svg {
        flex: none;
        width: 40px;
        height: 26px;
        border-bottom: 1.5px solid var(--ink);
    }
    .tile span {
        min-width: 0;
    }
    .tile b, .tile small {
        display: block;
        overflow: hidden;
        font-size: 15px;
        line-height: 20px;
        text-overflow: ellipsis;
        white-space: nowrap;
    }
    .tile small {
        color: var(--ink-soft);
        font-size: 14px;
        font-weight: 400;
        line-height: 18px;
    }
    .detail {
        display: flex;
        flex: none;
        flex-direction: column;
        gap: 8px;
        box-sizing: border-box;
        width: 340px;
        padding-left: 18px;
        border-left: 1px solid var(--line);
    }
    .detail h3 {
        font: 800 19px/24px var(--sans);
    }
    /* The longest recipe and the fields have the same room, so that nothing moves from one workout to the next. */
    .words {
        display: flex;
        flex-direction: column;
        gap: 3px;
        min-height: 126px;
    }
    .fields {
        display: grid;
        grid-template-columns: 1fr 1fr;
        gap: 3px 12px;
    }
    .fields span[aria-hidden] {
        display: block;
        font-size: 14px;
        line-height: 16px;
    }
    .switch {
        padding-top: 8px;
        border-top: 1px solid var(--line);
        font-size: 16px;
        font-weight: 700;
    }
    .picture {
        box-sizing: border-box;
        height: 120px;
        overflow: hidden;
        border: 1.5px solid var(--ink);
        border-radius: 5px;
        background: var(--tan-1);
    }
    .picture img, .picture svg {
        display: block;
        width: 100%;
        height: 100%;
        object-fit: cover;
    }
    .picture svg {
        box-sizing: border-box;
        padding-top: 14px;
    }
    .detail > p {
        min-height: 42px;
    }
    .ask {
        display: flex;
        align-items: center;
        gap: 12px;
        font-size: 15px;
        line-height: 1.35;
    }
    .ask .obc-field {
        flex: none;
        width: 96px;
        height: 42px;
        border: 1.5px solid var(--ink);
    }
    .ask input {
        color: var(--ink);
        font: 700 20px/1 var(--mono);
        appearance: textfield;
    }
    .ask input::-webkit-inner-spin-button {
        appearance: none;
    }
    .soft button {
        padding: 0;
        border: 0;
        background: none;
        color: var(--link);
        font: inherit;
        text-decoration: underline;
        text-underline-offset: 3px;
        cursor: pointer;
    }
    @media (max-width: 1040px) {
        .menu {
            flex-direction: column;
        }
        .detail {
            width: auto;
            padding: 12px 0 0;
            border-top: 1px solid var(--line);
            border-left: 0;
        }
        .words {
            min-height: 0;
        }
    }
    @media (max-width: 680px) {
        .list {
            grid-template-columns: repeat(2, minmax(0, 1fr));
        }
        .head {
            grid-column: 1 / -1;
        }
    }
</style>
