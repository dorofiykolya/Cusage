"""Publish all verified assets together, then synchronize the project's own Homebrew tap."""
import argparse
import base64
import json
import os
from pathlib import Path
import subprocess
import time


def gh(*args, payload=None, check=True):
    result = subprocess.run(["gh",*args],input=json.dumps(payload) if payload else None,
                            text=True,capture_output=True)
    if check and result.returncode:
        raise RuntimeError(result.stderr.strip() or result.stdout.strip())
    return result


def request(path):
    return json.loads(gh("api",path).stdout)


def sync_tap(repo, tag, recipe):
    branch=request(f"repos/{repo}")["default_branch"]
    path=f"repos/{repo}/contents/Casks/cusage.rb"
    for _ in range(3):
        # Dispatching an older tag must never downgrade the tap.
        latest = gh("api", f"repos/{repo}/releases/latest", check=False)
        if latest.returncode and "404" in latest.stderr:
            time.sleep(2)
            continue
        if latest.returncode:
            raise RuntimeError(latest.stderr)
        if json.loads(latest.stdout)["tag_name"] != tag:
            return
        found=gh("api",path,"--method","GET","-f",f"ref={branch}",check=False)
        payload={"branch":branch, "message":f"Update Homebrew cask for {tag}",
                 "content":base64.b64encode(recipe).decode()}
        if found.returncode==0:
            file=json.loads(found.stdout)
            if base64.b64decode(file["content"])==recipe:
                return
            payload["sha"]=file["sha"]
        elif "404" not in found.stderr:
            raise RuntimeError(found.stderr)
        write=gh("api",path,"--method","PUT","--input","-",payload=payload,check=False)
        if write.returncode==0:
            return
        if not any(code in write.stderr for code in ("409","422")):
            raise RuntimeError(write.stderr)
        time.sleep(2)
    raise RuntimeError("The default branch moved while updating the cask. Rerun this release job.")


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("tag")
    p.add_argument("assets",type=Path)
    args=p.parse_args()
    repo=os.environ["GITHUB_REPOSITORY"]
    tag=args.tag
    files=sorted(f for f in args.assets.iterdir() if f.is_file())
    if not any(f.name=="SHA256SUMS" for f in files):
        raise ValueError("Run release.py index before publishing")
    view=gh("release","view",tag,"--repo",repo,"--json","isDraft",check=False)
    if view.returncode==0 and not json.loads(view.stdout)["isDraft"]:
        # A previous attempt may have published successfully before updating the tap.
        # Use the public immutable recipe, not a potentially different new build.
        if "-" not in tag:
            public=gh("release","download",tag,"--repo",repo,"-p","cusage.rb","-O","-").stdout
            sync_tap(repo,tag,public.encode())
        return
    if view.returncode!=0:
        options=["--prerelease"] if "-" in tag else []
        gh("release","create",tag,"--repo",repo,"--verify-tag","--draft","--generate-notes",
           "--title",f"Cusage {tag}",*options)
    gh("release","upload",tag,"--repo",repo,*map(str,files),"--clobber")
    # Builds for different versions can overlap. Keep the update feed on the highest stable version.
    latest = gh("api", f"repos/{repo}/releases/latest", check=False)
    if latest.returncode and "404" not in latest.stderr:
        raise RuntimeError(latest.stderr)
    previous = json.loads(latest.stdout)["tag_name"] if latest.returncode == 0 else "v0.0.0"
    promote = "-" not in tag and tuple(map(int, tag[1:].split("."))) >= tuple(map(int, previous[1:].split(".")))
    gh("release", "edit", tag, "--repo", repo, "--draft=false", "--latest=" + str(promote).lower())
    if "-" not in tag:
        sync_tap(repo,tag,(args.assets/"cusage.rb").read_bytes())


if __name__=="__main__":
    main()
