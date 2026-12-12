def is_palindrome(text):
    lower = text.lower()
    return lower == lower[::-1]
