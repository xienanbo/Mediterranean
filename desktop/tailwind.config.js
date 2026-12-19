/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      colors: {
        ink: {
          950: "#0b0f14",
          900: "#10161d",
          800: "#16202a",
          700: "#1f2c39",
          600: "#2b3b4c",
        },
      },
    },
  },
  plugins: [],
};
