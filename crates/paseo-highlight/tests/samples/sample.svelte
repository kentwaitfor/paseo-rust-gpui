<!-- A comment -->
<script context="module" lang="ts">
  export type Kind = "a" | "b";
</script>
<script>
  import Box from "./Box.svelte";
  let count = 0;
  $: double = count * 2;
</script>

<svelte:head><title>{title}</title></svelte:head>
<svelte:window on:keydown|preventDefault={press} bind:innerWidth />

{#if count > 10 && { a: "}" }.a}
  <p class="big {count}" class:active={on} style:color="red">{count} &amp; {@html raw}</p>
{:else if /* } */ count}
  {@debug count, double}
{:else}
  {@const half = count / 2}
{/if}

{#each items as { id, name }, index (id)}
  <Box {id} {...$$props} on:click={() => (count += 1)} use:tip={"text"} let:item>{name}</Box>
{:else}
  none
{/each}

{#await load(1, 2) then value}{value}{:catch error}{error.message}{/await}
{#key count}<div in:fade out:fly={{ y: 2 }} transition:slide|local animate:flip />{/key}
{#other}x{/other}

<textarea bind:value>
  text
</textarea>
<input type=checkbox checked={`a${count}`} disabled>
<ul><li>One<li>Two</ul></wrong>
<style lang="scss">
  .big { color: $red; &:hover { margin: 0 } }
</style>
<style lang="less">.a { .b(); }</style>
