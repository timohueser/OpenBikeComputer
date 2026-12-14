"""Map token predictions to the shared word decoder, independent of tensor runtime."""
from decode import decode
from schema import INTENTS, LABELS, validate
from words import first_tokens


def validate_text(text):
    if not isinstance(text, str) or not text.strip() or len(text) > 80:
        raise ValueError('Use one sentence of 1 to 80 characters.')


def request_from_prediction(text, offsets, intent, tags):
    labels = [LABELS[int(tags[token])] if token is not None else 'O' for token in first_tokens(offsets, text)]
    request = decode(text, INTENTS[int(intent)], labels)
    validate(request)
    return request
