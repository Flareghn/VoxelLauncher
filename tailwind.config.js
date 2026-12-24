/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      colors: {
        // Змінні задаються в index.css та applyTheme() — так працюють OLED-режим і зміна акценту
        bg: "rgb(var(--bg) / <alpha-value>)",          // #09090B
        surface: "rgb(var(--surface) / <alpha-value>)", // #18181B
        raised: "rgb(var(--raised) / <alpha-value>)",   // #27272A
        muted: "#A1A1AA",
        accent: {
          DEFAULT: "rgb(var(--accent) / <alpha-value>)",      // #8B5CF6
          dark: "rgb(var(--accent-dark) / <alpha-value>)",    // #7C3AED
          alt: "#9333EA",
        },
      },
      fontFamily: {
        sans: ['"Segoe UI Variable Text"', '"Segoe UI"', "system-ui", "sans-serif"],
        display: ['"Segoe UI Variable Display"', '"Segoe UI"', "system-ui", "sans-serif"],
        mono: ['"Cascadia Mono"', "Consolas", "monospace"],
      },
      boxShadow: {
        glow: "0 0 36px -6px rgb(var(--accent) / 0.6)",
        "glow-sm": "0 0 18px -4px rgb(var(--accent) / 0.45)",
      },
    },
  },
  plugins: [],
};
