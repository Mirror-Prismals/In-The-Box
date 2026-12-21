"""Compatibility entry point for the individual Color Distortion build."""
from build_individual import ROOT, build

if __name__ == "__main__":
    build("color", ROOT / "dist")
