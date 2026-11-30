FROM rust:1-slim-bookworm AS build

RUN apt-get update \
    && apt-get install -y --no-install-recommends file gcc libc6-dev rpm \
    && rm -rf /var/lib/apt/lists/*

FROM ubuntu:24.04 AS repository

RUN apt-get update \
    && apt-get install -y --no-install-recommends apt-utils createrepo-c gnupg rpm \
    && rm -rf /var/lib/apt/lists/*
