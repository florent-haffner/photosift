.PHONY: run check lint test test-claude test-gpu format demo login calibrate

run:            ## open the web app (with local pre-sorting when the gpu extra is installed)
	uv run --extra gpu photosift

login:          ## sign Claude in with your claude.ai subscription
	uv run photosift login

check: lint test ## lint + tests (no Claude calls)

lint:
	uv run ruff check .
	uv run ruff format --check .

format:
	uv run ruff format .

test:
	uv run pytest

test-claude:    ## also checks real verdicts through your subscription (a few requests)
	uv run pytest -m claude

test-gpu:       ## local pre-sorting with the real SigLIP model (downloads it once, ~0.8 GB)
	uv run --extra gpu pytest -m gpu

calibrate:      ## measure the local pre-sorting against Claude: make calibrate DIR=~/Pictures/... [N=1500]
	uv run --extra gpu photosift calibrate "$(DIR)" --sample $(or $(N),1500)

demo:           ## build a messy sample library in ./sample-library to try the app on
	uv run python tests/sample_library.py sample-library
