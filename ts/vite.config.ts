// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html
import svg from "@poppanator/sveltekit-svg";
import adapter from "@sveltejs/adapter-static";
import { sveltekit } from "@sveltejs/kit/vite";
import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";
import { realpathSync } from "fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import preprocess from "svelte-preprocess";
import { defineConfig as defineViteConfig, mergeConfig } from "vite";
import { defineConfig as defineVitestConfig } from "vitest/config";

// This prevents errors being shown when opening VSCode on the root of the
// project, instead of the ts folder.
const tsFolder = dirname(fileURLToPath(import.meta.url));

const configure = (proxy: any, _options: any) => {
    proxy.on("error", (err: any) => {
        console.log("proxy error", err);
    });
    proxy.on("proxyReq", (proxyReq: any, req: any) => {
        console.log("Sending Request to the Target:", req.method, req.url);
    });
    proxy.on("proxyRes", (proxyRes: any, req: any) => {
        console.log("Received Response from the Target:", proxyRes.statusCode, req.url);
    });
};

const viteConfig = defineViteConfig({
    plugins: [
        sveltekit({
            // preprocess() slows things down by about 10%, but allows us to use :global { ... }
            preprocess: [vitePreprocess(), preprocess()],
            adapter: adapter(
                { pages: "../out/sveltekit", fallback: "index.html", precompress: false },
            ),
            alias: {
                "@tslib": join(tsFolder, "lib/tslib"),
                "@generated": join(tsFolder, "../out/ts/lib/generated"),
            },
            files: {
                routes: join(tsFolder, "routes"),
            },
            // outside of out/; as things break when out/ is a symlink
            outDir: join(tsFolder, ".svelte-kit"),
            prerender: {
                crawl: false,
                entries: [],
            },
            csp: { mode: "hash", directives: { "script-src": ["self"] } },
        }),
        svg({ svgoOptions: { plugins: [{ name: "cleanupIds", params: { remove: false } }] } }),
        // Lightning CSS doesn't have OpenBSD support; instead, override SvelteKit's
        // resolved configuration to use esbuild for CSS minification.
        process.platform === "openbsd" && {
            name: "openbsd-css-minify",
            enforce: "post",
            configResolved(config) {
                config.build.cssMinify = "esbuild";
                for (const environment of Object.values(config.environments)) {
                    environment.build.cssMinify = "esbuild";
                }
            },
        },
    ],
    cacheDir: "../node_modules/.vite",
    build: {
        reportCompressedSize: false,
        // defaults use chrome87, but we need 77 for qt 5.14
        target: ["es2020", "edge88", "firefox78", "chrome77", "safari14"],
    },
    server: {
        host: "127.0.0.1",
        fs: {
            // Allow serving files project root and out dir
            allow: [
                // realpathSync(".."),
                // "/home/dae/Local/build/anki/node_modules",
                realpathSync("../out"),
                // realpathSync("../out/node_modules"),
            ],
        },
        proxy: {
            "/_anki": {
                target: "http://127.0.0.1:40000",
                changeOrigin: true,
                autoRewrite: true,
                configure,
            },
        },
    },
});

const vitestConfig = defineVitestConfig({
    test: {
        include: ["**/*.{test,spec}.{js,ts}"],
        exclude: ["tests/e2e/**", "node_modules/**"],
        coverage: {
            include: ["{lib,routes,editable,editor,html-filter,reviewer,tools}/**/*.{ts,js,svelte}"],
            // The test command runs from ts/. Emit repository-relative LCOV paths
            // so a later SonarCloud job can resolve them after downloading the
            // report into a fresh checkout.
            reporter: process.env.ANKI_COVERAGE_HTML
                ? ["text-summary", ["lcov", { projectRoot: ".." }], "json-summary", "html"]
                : ["text-summary", ["lcov", { projectRoot: ".." }], "json-summary"],
        },
    },
});

export default mergeConfig(viteConfig, vitestConfig);
