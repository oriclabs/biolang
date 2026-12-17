# Benchmark environment: BioLang, Python and R in one image.
#
# One image rather than three, deliberately. Comparing a number from one
# container against a number from another — or worse, against the host — makes
# the container a source of variance rather than a control for it. Everything
# here is measured by the same kernel, the same CPU governor and the same libc.
#
# What this fixes: reproducibility and environment drift. An earlier attempt at
# an R comparison died because the system R library under Program Files was not
# writable, which is exactly the class of problem an image removes.
#
# What this does NOT fix: fairness. The two worst bugs this harness has had were
# design bugs — Python handed a pre-loaded string while BioLang was charged for
# parsing a megabase, and a "FASTA parse" workload that was really timing
# `import Bio`. A container would have reproduced both faithfully and lent them
# the authority of a pinned environment. Fairness lives in the harness.
#
#   docker build -f bench/Dockerfile -t biolang-bench .
#   docker run --rm -v "$PWD/bench:/out" biolang-bench
#
# Pin the CPU for less variance:
#   docker run --rm --cpuset-cpus=0-3 -v "$PWD/bench:/out" biolang-bench

# Bioconductor image: R plus Biostrings already built, which otherwise takes
# twenty minutes to compile from source. Pinned to an R patch release so the
# R here is the R the suite measures (.github/workflows/benchmarks.yml).
FROM bioconductor/bioconductor_docker:RELEASE_3_24-R-4.6.2

ARG DEBIAN_FRONTEND=noninteractive

# Which BioLang to measure. Empty (the default) builds this tree from source.
# A version (--build-arg BL_VERSION=1.9.1) installs that release's
# biolang-linux-x86_64.tar.gz instead, checked against the release's
# checksums.sha256, so published figures are for the binary users download.
ARG BL_VERSION=""

# Python comparators. Versions are pinned so a rerun months later measures the
# same libraries; an unpinned benchmark compares against a moving target.
# The interpreter is pinned too: the R 4.6 image's system Python is 3.14, for
# which these pins have no wheels (pydivsufsort then builds without its C
# library and fails at import). uv installs CPython 3.12 into a venv that comes
# first on PATH, the same minor version the suite workflow measures.
RUN python3 -m pip install --no-cache-dir --break-system-packages uv==0.13.17 && \
    uv venv --python 3.12 /opt/bench && \
    VIRTUAL_ENV=/opt/bench uv pip install --no-cache \
      biopython==1.88 \
      edlib==1.3.9.post1 \
      hmmlearn==0.3.3 \
      numpy==2.2.6 \
      pydivsufsort==0.0.15 && \
    /opt/bench/bin/python3 -c "import sys, Bio, numpy, edlib, hmmlearn, pydivsufsort; print(sys.version, Bio.__version__, numpy.__version__)"
ENV PATH="/opt/bench/bin:${PATH}"

# Biostrings is *not* in the base image — it ships BiocManager and the
# Bioconductor repositories, not the packages themselves. Assuming otherwise is
# what broke the first build of this file.
RUN Rscript -e 'BiocManager::install("Biostrings", ask = FALSE, update = FALSE)' && \
    Rscript -e 'suppressPackageStartupMessages(library(Biostrings)); cat("Biostrings", as.character(packageVersion("Biostrings")), "\n")'

WORKDIR /src
# Cargo.lock is not committed (.gitignore), so it is optional here: a source
# build resolves one, and a release install does not need it.
COPY Cargo.toml Cargo.lock* ./
COPY crates ./crates
# Rust only for a source build: rather than trusting a copied binary that may
# have been built against a different libc.
RUN set -eu; \
    if [ -z "$BL_VERSION" ]; then \
      curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
        | sh -s -- -y --default-toolchain stable --profile minimal; \
      . /root/.cargo/env; \
      cargo build --release -p bl-cli; \
      cargo --version; \
    else \
      base="https://github.com/oriclabs/biolang/releases/download/v${BL_VERSION}"; \
      mkdir -p /tmp/bl target/release; cd /tmp/bl; \
      curl -fsSLO --retry 5 --retry-all-errors "$base/biolang-linux-x86_64.tar.gz"; \
      curl -fsSLO --retry 5 --retry-all-errors "$base/checksums.sha256"; \
      grep ' biolang-linux-x86_64.tar.gz$' checksums.sha256 | sha256sum -c -; \
      tar xzf biolang-linux-x86_64.tar.gz; \
      install -m 755 bl /src/target/release/bl; \
      cd /src; rm -rf /tmp/bl; \
    fi; \
    ./target/release/bl --version

COPY bench ./bench

# Results land in /out so a bind mount captures them; without the mount they
# stay in the container and the run is merely a smoke test.
CMD ["sh", "-c", "python3 bench/harness.py --json /out/results-container.json"]
