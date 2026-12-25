<script lang="ts">
  import {
    Button, Chip, COLOR_ROLES, CORNER, Icon, ICON_NAMES, NumberDisplay, SHAPE_NAMES, ShapeMorph, Slider, TOKEN_NAMES, TYPE_SCALE,
    accentColors, buildScheme, contrastRatio, motion, springToLinear, theme, DEFAULT_ACCENTS, type MaterialShapeName,
  } from '../../src';
  import Section from '../Section.svelte';

  const scheme = $derived(buildScheme({ seed: theme.seed, dark: theme.dark, variant: theme.variant, contrast: theme.contrast }));
  const groups = [
    ['Primary', ['primary', 'onPrimary', 'primaryContainer', 'onPrimaryContainer']],
    ['Secondary', ['secondary', 'onSecondary', 'secondaryContainer', 'onSecondaryContainer']],
    ['Tertiary', ['tertiary', 'onTertiary', 'tertiaryContainer', 'onTertiaryContainer']],
    ['Surface', ['surface', 'surfaceContainerLowest', 'surfaceContainerLow', 'surfaceContainer', 'surfaceContainerHigh', 'surfaceContainerHighest', 'onSurface', 'onSurfaceVariant', 'outline', 'outlineVariant']],
    ['Inverse + error', ['inverseSurface', 'inverseOnSurface', 'inversePrimary', 'error', 'onError', 'errorContainer', 'onErrorContainer']],
  ] as const;
  const PAIRS: Record<string, string> = {
    primary: 'onPrimary', primaryContainer: 'onPrimaryContainer', secondary: 'onSecondary', secondaryContainer: 'onSecondaryContainer',
    tertiary: 'onTertiary', tertiaryContainer: 'onTertiaryContainer', error: 'onError', errorContainer: 'onErrorContainer',
    surface: 'onSurface', surfaceContainerLowest: 'onSurface', surfaceContainerLow: 'onSurface', surfaceContainer: 'onSurface',
    surfaceContainerHigh: 'onSurface', surfaceContainerHighest: 'onSurface', inverseSurface: 'inverseOnSurface',
  };
  const pairFor = (r: string) => PAIRS[r] ?? null;
  /** on-roles without their own container are drawn on the surface they are meant for. */
  const OWNER: Record<string, string> = { onSurfaceVariant: 'surfaceContainerHighest', inversePrimary: 'inverseSurface' };
  const readable = (bg: string) => (contrastRatio(bg, scheme.onSurface) >= contrastRatio(bg, scheme.surface) ? scheme.onSurface : scheme.surface);

  const accents = $derived(DEFAULT_ACCENTS.map((a) => ({ ...a, ...accentColors(a.hex, theme.seed, theme.dark) })));

  const typeRoles = Object.entries(TYPE_SCALE);

  let from = $state<MaterialShapeName>('Circle');
  let to = $state<MaterialShapeName>('Cookie9Sided');
  let prog = $state(0);
  let morphed = $state(false);
  const FEATURED: MaterialShapeName[] = ['Circle', 'Cookie9Sided', 'Cookie12Sided', 'Sunny', 'Pentagon', 'Clover4Leaf', 'SoftBurst', 'Flower', 'Heart'];

  let counter = $state(7);
  let replay = $state(0);
  const curves = $derived(TOKEN_NAMES.map((t) => ({ t, lin: motion.linear(t), spec: motion.spring(t) })));
  const plot = (pts: ReadonlyArray<readonly [number, number]>) => pts.map(([x, y]) => `${(x * 100).toFixed(1)},${(52 - y * 40).toFixed(1)}`).join(' ');
  void springToLinear;
</script>

<div class="g-page">
  <Section title="Colour" note="One seed colour becomes the whole scheme: seed to HCT to the Material 3 Expressive 2025 vibrant dynamic scheme (light and dark generated together). Change the seed in the palette button, top right.">
    <div class="groups">
      {#each groups as [name, roles]}
        <div class="grp">
          <h3 class="type-label-large-emph">{name}</h3>
          <div class="sw">
            {#each roles as r}
              {@const pair = pairFor(r)}
              {@const owner = OWNER[r] ?? (r.startsWith('on') ? Object.keys(PAIRS).find((k) => PAIRS[k] === r) : undefined)}
              {@const bg = owner ? scheme[owner as keyof typeof scheme] : scheme[r]}
              {@const fg = owner ? scheme[r] : pair ? scheme[pair as keyof typeof scheme] : readable(bg)}
              {@const ok = contrastRatio(bg, fg) >= 4.5}
              <div class="chipc" style:background={bg} style:color={ok ? fg : scheme.onSurface}>
                <span class="n" class:tag={!ok} style:--tag-bg={scheme.surface}>{r}</span>
                <span class="h" class:tag={!ok} style:--tag-bg={scheme.surface}>{scheme[r]}{#if pair} / {contrastRatio(scheme[r], scheme[pair as keyof typeof scheme]).toFixed(1)}:1{/if}</span>
              </div>
            {/each}
          </div>
        </div>
      {/each}
      <div class="grp">
        <h3 class="type-label-large-emph">Accents (harmonised to the seed)</h3>
        <div class="sw">
          {#each accents as a}
            <div class="chipc" style:background={a.container} style:color={a.onContainer}>
              <span class="dot" style:background={a.accent}></span>
              <span class="n">{a.id}</span><span class="h">{a.accent}</span>
            </div>
          {/each}
        </div>
      </div>
    </div>
  </Section>

  <Section title="Typography" note="Roboto Flex, variable (wght 100-1000, wdth 50-125, opsz 8-48). Left: baseline. Right: Emphasized (heavier, same metrics).">
    <div class="types">
      {#each typeRoles as [role, s]}
        <div class="trow">
          <span class="type-{role}">{role.replace('-', ' ')}</span>
          <span class="type-{role}-emph e">{role.split('-')[0]} emphasized</span>
          <span class="meta type-label-small">{s.size}/{s.line} w{s.weight}/{s.emphasized}</span>
        </div>
      {/each}
    </div>
    <div class="num-demo">
      <NumberDisplay value={counter} size={96} unit="days" />
    </div>
    <div class="g-grid">
      <Button variant="tonal" size="s" onclick={() => (counter += 1)}>+1</Button>
      <Button variant="tonal" size="s" onclick={() => (counter += 10)}>+10</Button>
      <Button variant="outlined" size="s" onclick={() => (counter = Math.max(0, counter - 1))}>-1</Button>
      <Button variant="text" size="s" onclick={() => (counter = 7)}>Reset</Button>
    </div>
  </Section>

  <Section title="Shape" note="Corner tokens, the 35 Material shapes and spring morphing (progress may overshoot past 1).">
    <div class="g-grid">
      {#each Object.entries(CORNER).filter(([k]) => k !== 'none') as [k, v]}
        <div class="g-col" style="justify-items:center">
          <div class="corner" style:border-radius="{Math.min(v, 36)}px"></div>
          <span class="g-cap">{k}<br />{v === 9999 ? 'full' : `${v}px`}</span>
        </div>
      {/each}
    </div>
    <div class="morph-demo">
      <div class="stage"><ShapeMorph {from} {to} progress={prog} size={128} /></div>
      <div class="ctl">
        <Slider label="Morph progress" min={0} max={1.2} step={0.01} bind:value={prog} format={(v) => v.toFixed(2)} />
        <div class="g-grid">
          <Button variant="tonal" size="s" toggle bind:selected={morphed} onclick={() => (prog = morphed ? 1 : 0)}>Toggle</Button>
          <span class="g-cap">from {from} to {to}</span>
        </div>
      </div>
      <ShapeMorph {from} {to} {morphed} size={72} class="live" />
    </div>
    <div class="shapes" role="group" aria-label="Pick morph target">
      {#each SHAPE_NAMES as n}
        <button class="shp" class:on={to === n} onclick={() => (to = n)} title={n} aria-label={n} aria-pressed={to === n}>
          <ShapeMorph from={n} to={n} size={36} />
        </button>
      {/each}
    </div>
    <div class="g-grid" role="group" aria-label="Pick the starting shape">
      {#each FEATURED as n}<Chip kind="filter" selected={from === n} onclick={() => (from = n)}>{n}</Chip>{/each}
    </div>
  </Section>

  <Section title="Motion" note="Compose MotionScheme springs (expressive and standard), converted to CSS linear() curves under the current speed and reduced-motion settings. Press replay to see each curve move a dot.">
    <div class="curves">
      {#each curves as c}
        <div class="curve">
          <svg viewBox="0 0 100 60" aria-hidden="true" focusable="false">
            <line x1="0" y1="52" x2="100" y2="52" class="ax" /><line x1="0" y1="12" x2="100" y2="12" class="ax" />
            <polyline points={plot(c.lin.points)} class="ln" />
          </svg>
          <div class="track">
            {#key replay + motion.scheme + motion.speed + String(motion.reduced)}
              <i class="ball" style:animation="travel {c.lin.durationMs}ms {c.lin.easing} both"></i>
            {/key}
          </div>
          <span class="g-cap">{c.t}<br />zeta {c.spec.dampingRatio} / k {Math.round(c.spec.stiffness)} / {c.lin.durationMs} ms / over {(c.lin.overshoot * 100).toFixed(1)}%</span>
        </div>
      {/each}
    </div>
    <Button variant="tonal" icon="restart_alt" onclick={() => replay++}>Replay</Button>
  </Section>

  <Section title="Icons" note={`Material Symbols Rounded, subset to ${ICON_NAMES.length} glyphs (FILL and wght axes animate on state).`}>
    <div class="icons">
      {#each ICON_NAMES as n}
        <span class="ic" title={n}><Icon name={n} size={24} /></span>
      {/each}
    </div>
    <div class="g-grid">
      {#each [0, 0.5, 1] as f}<span class="g-col" style="justify-items:center"><Icon name="favorite" size={40} fill={f} /><span class="g-cap">FILL {f}</span></span>{/each}
      {#each [300, 400, 700] as wg}<span class="g-col" style="justify-items:center"><Icon name="star" size={40} weight={wg} fill /><span class="g-cap">wght {wg}</span></span>{/each}
    </div>
  </Section>
</div>

<style>
  .groups { display: grid; gap: 20px; }
  .grp h3 { margin-bottom: 8px; color: var(--md-sys-color-on-surface-variant); }
  .sw { display: grid; grid-template-columns: repeat(auto-fill, minmax(150px, 1fr)); gap: 6px; }
  .chipc { display: grid; gap: 2px; padding: 10px 12px; border-radius: 16px; min-height: 64px; align-content: end; font-size: 12px; line-height: 16px; border: 1px solid color-mix(in srgb, var(--md-sys-color-outline) 25%, transparent); position: relative; }
  .chipc .n { font-weight: 700; }
  .chipc .h { font-variant-numeric: tabular-nums; font-size: 11px; }
  .tag { justify-self: start; padding: 0 6px; border-radius: 6px; background: var(--tag-bg); }
  .dot { position: absolute; top: 10px; right: 10px; width: 14px; height: 14px; border-radius: 50%; }
  .types { display: grid; gap: 4px; }
  .trow { display: grid; grid-template-columns: minmax(0, 1fr); gap: 2px; padding-block: 8px; border-bottom: 1px solid var(--md-sys-color-outline-variant); }
  .trow .e { color: var(--md-sys-color-primary); }
  .trow .meta { color: var(--md-sys-color-on-surface-variant); }
  @media (min-width: 900px) { .trow { grid-template-columns: 1fr 1fr 110px; align-items: baseline; } }
  .trow span:first-child, .trow .e { overflow-wrap: anywhere; }
  .num-demo { display: grid; gap: 12px; padding: 20px; border-radius: 28px; background: var(--md-sys-color-primary-container); color: var(--md-sys-color-on-primary-container); }
  .corner { width: 64px; height: 64px; background: var(--md-sys-color-primary); }
  .morph-demo { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; gap: 20px; padding: 20px; border-radius: 28px; background: var(--md-sys-color-surface-container); }
  .stage { color: var(--md-sys-color-tertiary); display: grid; place-items: center; }
  .morph-demo :global(.live) { color: var(--md-sys-color-secondary); }
  .ctl { display: grid; gap: 8px; min-width: 0; }
  @media (max-width: 560px) { .morph-demo { grid-template-columns: 1fr; justify-items: center; } .ctl { width: 100%; } }
  .shapes { display: grid; grid-template-columns: repeat(auto-fill, minmax(48px, 1fr)); gap: 4px; }
  .shp { display: grid; place-items: center; height: 48px; border-radius: 16px; color: var(--md-sys-color-on-surface-variant); transition: background-color 150ms; }
  .shp.on { background: var(--md-sys-color-secondary-container); color: var(--md-sys-color-on-secondary-container); }
  .curves { display: grid; grid-template-columns: repeat(auto-fill, minmax(220px, 1fr)); gap: 12px; }
  .curve { display: grid; gap: 6px; padding: 12px; border-radius: 20px; background: var(--md-sys-color-surface-container-low); }
  .curve svg { width: 100%; height: 60px; }
  .ax { stroke: var(--md-sys-color-outline-variant); stroke-width: 0.5; }
  .ln { fill: none; stroke: var(--md-sys-color-primary); stroke-width: 1.6; stroke-linejoin: round; vector-effect: non-scaling-stroke; }
  .track { position: relative; height: 20px; border-radius: 10px; background: var(--md-sys-color-surface-container-highest); }
  .ball { position: absolute; top: 2px; left: 2px; width: 16px; height: 16px; border-radius: 50%; background: var(--md-sys-color-primary); }
  @keyframes -global-travel { from { left: 2px; } to { left: calc(100% - 18px); } }
  .icons { display: grid; grid-template-columns: repeat(auto-fill, minmax(40px, 1fr)); gap: 2px; color: var(--md-sys-color-on-surface-variant); }
  .ic { display: grid; place-items: center; height: 40px; }
</style>
