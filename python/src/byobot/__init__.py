"""byobot: bring your own bot.

One local database for your health data, and one command registry that
serves it to people (the ``byobot`` CLI) and to agents (``byobot mcp``).
"""

from importlib.metadata import version

__version__ = version("byobot")
