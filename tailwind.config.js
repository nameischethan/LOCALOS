/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      colors: {
        canvas: "#0d0e12",
        surface: "#14161b",
        raised: "#1a1d24",
        line: "rgba(255,255,255,0.07)",
        ink: { DEFAULT: "#e7e9ee", dim: "#9aa0ad", faint: "#656b78" },
        accent: { DEFAULT: "#818cf8", strong: "#6366f1", soft: "rgba(129,140,248,0.12)" },
        ok: "#4ade80",
        warn: "#fbbf24",
        bad: "#f87171",
      },
      // System fonts only: LOCAL OS must look right with no internet.
      fontFamily: {
        sans: ["Inter", "-apple-system", "BlinkMacSystemFont", "Segoe UI", "Roboto", "Helvetica Neue", "Arial", "sans-serif"],
        mono: ["ui-monospace", "SFMono-Regular", "Menlo", "Consolas", "monospace"],
      },
      boxShadow: { card: "0 1px 0 rgba(255,255,255,0.03) inset, 0 8px 24px -12px rgba(0,0,0,0.6)" },
    },
  },
  plugins: [],
};
