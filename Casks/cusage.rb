cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.3.0"
  sha256 arm:   "2bbf27b54593388eb3a5cb22485e3184ada2de8a35eda085d930e13b19f8e597",
         intel: "9c32771695e7e4a46d2d0e0c3166399f880ac69922f9e87a5c9509671194aa73"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
