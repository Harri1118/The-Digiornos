import { serve } from "bun";
import index from "./index.html";

const server = serve({
  // Railway (and most hosts) provide the port in $PORT and route traffic to it from outside the
  // container, so listen on that port on all interfaces. Locally this falls back to :3000.
  port: Number(process.env.PORT) || 3000,
  hostname: "0.0.0.0",

  routes: {
    // Serve index.html for all unmatched routes.
    "/*": index,

    "/api/hello": {
      async GET(req) {
        return Response.json({
          message: "Hello, world!",
          method: "GET",
        });
      },
      async PUT(req) {
        return Response.json({
          message: "Hello, world!",
          method: "PUT",
        });
      },
    },

    "/api/hello/:name": async req => {
      const name = req.params.name;
      return Response.json({
        message: `Hello, ${name}!`,
      });
    },
  },

  development: process.env.NODE_ENV !== "production" && {
    // Enable browser hot reloading in development
    hmr: true,

    // Echo console logs from the browser to the server
    console: true,
  },
});

console.log(`🚀 Server listening on 0.0.0.0:${server.port} (${server.url})`);
