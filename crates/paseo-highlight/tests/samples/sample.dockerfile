# syntax=docker/dockerfile:1
  # An indented comment
ARG VERSION=20 # not a comment
FROM node:20-alpine AS build
from debian as other-stage
FROM scratch # wrong
FROM scratch
WORKDIR /app
COPY --from=build ["package.json", "a \"b\"", './']
RUN ["npm", "ci"]
CMD [ "node", "server.js", "a\\", "open
"next", 1 ]
RUN npm ci && \
    echo "a 'b' \" c" 'd "e"' \
    # a comment in between
    && echo "open \
  still" done
RUN echo 'x' "y
z \" w" more 'q
r' end
EXPOSE 80 443/tcp
EXPOSE 8080
EXPOSE $PORT
ENV NAME=value OTHER="x y"
USER
ONBUILD  # only a comment
HEALTHCHECK --interval=5m CMD curl -f http://localhost/ || exit 1
LABEL maintainer='someone' `
shell ["bash", "-c"]
INVALID instruction
