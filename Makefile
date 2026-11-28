.PHONY: run check lint test test-claude format demo login

run:            ## open the web app
	uv run photosift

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

demo:           ## build a messy sample library in ./sample-library to try the app on
	uv run python tests/sample_library.py sample-library
