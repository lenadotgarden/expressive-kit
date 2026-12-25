<script lang="ts">
  import type { HTMLInputAttributes } from 'svelte/elements';
  import Icon from '../icons/Icon.svelte';
  import type { IconName } from '../icons/names';

  interface Props extends Omit<HTMLInputAttributes, 'class' | 'value' | 'prefix'> {
    label: string;
    value?: string;
    variant?: 'filled' | 'outlined';
    supporting?: string;
    /** Shown instead of `supporting` and switches the field to the error state. */
    error?: string;
    leadingIcon?: IconName;
    trailingIcon?: IconName;
    ontrailing?: () => void;
    trailingLabel?: string;
    prefixText?: string;
    suffixText?: string;
    multiline?: boolean;
    rows?: number;
    class?: string;
    force?: string;
  }
  let {
    label,
    value = $bindable(''),
    variant = 'filled',
    supporting,
    error,
    leadingIcon,
    trailingIcon,
    ontrailing,
    trailingLabel,
    prefixText,
    suffixText,
    multiline = false,
    rows = 3,
    disabled = false,
    maxlength,
    class: cls = '',
    force,
    ...rest
  }: Props = $props();
  const id = $props.id();
  let focused = $state(false);
  const hasValue = $derived(value.length > 0);
  // date/time inputs always draw a format hint (mm/dd/yyyy), so their label must stay floated or it overprints it
  const nativeHint = $derived(['date', 'time', 'datetime-local', 'month', 'week'].includes(String(rest.type ?? '')));
  const floated = $derived(focused || hasValue || nativeHint || !!prefixText || force?.includes('focus'));
  const note = $derived(error ?? supporting);
</script>

<div class="tf {cls}" data-variant={variant} data-error={error ? '' : undefined} data-disabled={disabled || undefined} data-focused={focused || force?.includes('focus') || undefined} data-hover={force?.includes('hover') || undefined}>
  <div class="field">
    {#if leadingIcon}<span class="lead"><Icon name={leadingIcon} size={24} /></span>{/if}
    <div class="inner">
      <label for={id} class="lbl" class:floated>{label}</label>
      <div class="line">
        {#if prefixText && floated}<span class="fix">{prefixText}</span>{/if}
        {#if multiline}
          <textarea {id} {rows} bind:value {disabled} {maxlength} aria-invalid={error ? true : undefined} aria-describedby={note ? `${id}-note` : undefined} onfocus={() => (focused = true)} onblur={() => (focused = false)} {...(rest as Record<string, unknown>)}></textarea>
        {:else}
          <input {id} bind:value {disabled} {maxlength} aria-invalid={error ? true : undefined} aria-describedby={note ? `${id}-note` : undefined} onfocus={() => (focused = true)} onblur={() => (focused = false)} {...rest} />
        {/if}
        {#if suffixText && floated}<span class="fix">{suffixText}</span>{/if}
      </div>
    </div>
    {#if error}
      <span class="trail err"><Icon name="error" size={24} fill /></span>
    {:else if trailingIcon}
      {#if ontrailing}
        <button type="button" class="trail btn sl hit" aria-label={trailingLabel ?? trailingIcon} onclick={ontrailing} {disabled}><Icon name={trailingIcon} size={24} /></button>
      {:else}<span class="trail"><Icon name={trailingIcon} size={24} /></span>{/if}
    {/if}
    <span class="outline" aria-hidden="true"></span>
    <span class="active-ind" aria-hidden="true"></span>
  </div>
  {#if note || maxlength}
    <div class="below">
      <span id="{id}-note" class="note" role={error ? 'alert' : undefined}>{note}</span>
      {#if maxlength}<span class="count">{value.length}/{maxlength}</span>{/if}
    </div>
  {/if}
</div>

<style>
  .tf {
    --tf-bg: var(--md-sys-color-surface-container-highest);
    --tf-line: var(--md-sys-color-on-surface-variant);
    --tf-accent: var(--md-sys-color-primary);
    --tf-text: var(--md-sys-color-on-surface);
    --tf-notch: var(--md-sys-color-surface);
    display: grid;
    gap: 4px;
    min-width: 0;
    width: 100%;
  }
  .field {
    position: relative;
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 56px;
    padding-inline: 16px;
    background: var(--tf-bg);
    border-radius: 16px 16px 4px 4px;
    color: var(--md-sys-color-on-surface-variant);
    transition:
      border-radius var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      background-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  [data-variant='outlined'] .field {
    background: transparent;
    border-radius: 16px;
  }
  .inner {
    position: relative;
    flex: 1;
    min-width: 0;
    align-self: stretch;
    display: flex;
    flex-direction: column;
    justify-content: center;
  }
  .lbl {
    position: absolute;
    inset-inline: 0 auto;
    top: 16px;
    transform-origin: left top;
    font-size: 16px;
    line-height: 24px;
    letter-spacing: 0.5px;
    color: var(--md-sys-color-on-surface-variant);
    pointer-events: none;
    white-space: nowrap;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    transition:
      translate var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      scale var(--m3e-motion-fast-spatial-duration) var(--m3e-motion-fast-spatial-easing),
      color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  .lbl.floated {
    translate: 0 -10px;
    scale: 0.75;
  }
  [data-variant='outlined'] .lbl.floated {
    translate: 0 -26px;
    padding-inline: 4px;
    margin-inline: -4px;
    background: var(--tf-notch);
    border-radius: 4px;
  }
  :global([dir='rtl']) .lbl { transform-origin: right top; }
  .line {
    display: flex;
    align-items: baseline;
    gap: 2px;
  }
  /* the input box spans the whole field height, so every click inside the field focuses it (and it is a 52 px target) */
  input,
  textarea {
    flex: 1;
    width: 100%;
    min-width: 0;
    border: 0;
    outline: 0;
    background: transparent;
    padding: 22px 0 6px;
    color: var(--tf-text);
    caret-color: var(--tf-accent);
    font-size: 16px;
    line-height: 24px;
    letter-spacing: 0.5px;
    resize: none;
  }
  [data-variant='outlined'] input,
  [data-variant='outlined'] textarea {
    padding-block: 14px;
  }
  input::placeholder,
  textarea::placeholder {
    color: transparent;
  }
  .floated ~ .line input::placeholder,
  .floated ~ .line textarea::placeholder {
    color: color-mix(in srgb, var(--md-sys-color-on-surface-variant) 70%, transparent);
  }
  .fix {
    color: var(--md-sys-color-on-surface-variant);
    font-size: 16px;
    line-height: 24px;
    padding-top: 22px;
    padding-bottom: 6px;
  }
  [data-variant='outlined'] .fix {
    padding-block: 14px;
  }
  .lead,
  .trail {
    display: grid;
    place-items: center;
    flex: none;
  }
  .trail.btn {
    width: 40px;
    height: 40px;
    margin-inline-end: -8px;
    border-radius: 50%;
  }
  .active-ind {
    position: absolute;
    inset-inline: 0;
    bottom: 0;
    height: 1px;
    background: var(--tf-line);
    scale: 1 1;
    transition: background-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  .active-ind::after {
    content: '';
    position: absolute;
    inset-inline: 0;
    bottom: 0;
    height: 2px;
    background: var(--tf-accent);
    scale: 0 1;
    transition: scale var(--m3e-motion-default-spatial-duration) var(--m3e-motion-default-spatial-easing);
  }
  [data-variant='outlined'] .active-ind {
    display: none;
  }
  .outline {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    border: 1px solid var(--tf-line);
    pointer-events: none;
    opacity: 0;
    transition:
      border-color var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing),
      border-width var(--m3e-motion-fast-effects-duration) var(--m3e-motion-fast-effects-easing);
  }
  [data-variant='outlined'] .outline {
    opacity: 1;
    border-color: var(--md-sys-color-outline);
  }
  .tf[data-focused] .active-ind::after {
    scale: 1 1;
  }
  .tf[data-focused] .lbl,
  .tf[data-focused] .lead {
    color: var(--tf-accent);
  }
  [data-variant='outlined'][data-focused] .outline {
    border: 2px solid var(--tf-accent);
    inset: -1px;
  }
  .tf[data-focused] .field {
    border-end-start-radius: 4px;
  }
  @media (hover: hover) {
    .field:hover { background: color-mix(in srgb, var(--tf-bg), var(--md-sys-color-on-surface) 4%); }
    [data-variant='outlined'] .field:hover { background: transparent; }
    [data-variant='outlined'] .field:hover .outline { border-color: var(--md-sys-color-on-surface); }
  }
  .tf[data-hover] .field { background: color-mix(in srgb, var(--tf-bg), var(--md-sys-color-on-surface) 4%); }
  .below {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    padding-inline: 16px;
    font-size: 12px;
    line-height: 16px;
    letter-spacing: 0.4px;
    color: var(--md-sys-color-on-surface-variant);
  }
  .tf[data-error] {
    --tf-line: var(--md-sys-color-error);
    --tf-accent: var(--md-sys-color-error);
  }
  .tf[data-error] .lbl,
  .tf[data-error] .below,
  .tf[data-error] .err {
    color: var(--md-sys-color-error);
  }
  [data-variant='outlined'][data-error] .outline {
    border-color: var(--md-sys-color-error);
  }
  .tf[data-disabled] {
    opacity: 0.38;
  }
</style>
