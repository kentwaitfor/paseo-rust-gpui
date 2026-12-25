<template>
  <!-- A comment -->
  <div id="app" :class="{ active: isOn }" @click.prevent="count++" v-bind:title='name'>
    {{ message.split("").reverse().join("") }} and {{ ok ? "}}" : 1 }}, {{}} { no }
    <item v-for="(item, index) in items" :key=item.id v-if=" a && b " v-else #default="{ row }"/>
    <p v-html="raw">&amp; {{ `a${b}` }}</p>
    <input v-model.number="age" .value="x" plain="text" disabled>
  </div>
</template>

<script>
export default { data() { return { count: 0 }; } };
</script>
<script setup lang="ts">
const props = defineProps<{ name: string }>();
</script>
<script lang="tsx">const a = <b c={1}>x</b>;</script>
<script src="./a.js">not read</script>

<style scoped lang="scss">
.active { color: v-bind(color); .b { margin: 0 } }
</style>
<i18n>{ "a": "b" }</i18n>
